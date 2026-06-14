# Issue #117 Dependency Footprint and RustSec Advisory Plan

## Objective

Reduce avoidable native/heavy dependency footprint and narrow the live `RUSTSEC-2025-0141` advisory path without changing public tool names or rendering/search user contracts.

## Observed Baseline

- Observed: `Cargo.toml` directly depends on `fff-search = "0.9.3"` and `syntect` with `default-features = false`, `default-syntaxes`, `default-themes`, and `regex-onig`.
- Observed: `cargo tree -i bincode --edges normal,build,dev` currently shows `bincode v1.3.3` through both `fff-search -> heed -> heed-types` and `syntect`.
- Observed: `cargo tree -i git2`, `cargo tree -i heed`, and `cargo tree -i onig` show `git2`/`heed` via `fff-search` and `onig` via `syntect`.
- Observed: `src/tools/fff.rs` uses `fff_search::{FilePicker, SharedFilePicker, SharedFrecency, GrepSearchOptions, parse_grep_query}` for both `fffind` and the first `ffgrep` attempt.
- Observed: `src/tools/grep.rs` already has bounded `rg` and pure Rust fallback search paths after the FFF adapter.
- Observed: `src/rendering/highlight.rs` uses `syntect::SyntaxSet::load_defaults_newlines()` and `ThemeSet::load_defaults()`; existing tests only require recognized code to produce non-fallback roles and unknown language to fall back.
- Observed: `deny.toml` ignores `RUSTSEC-2025-0141` with rationale naming both `syntect` and `fff-search/heed`.
- Inferred: `fff-search` is the largest removable footprint win because its direct dependency unconditionally pulls `git2`, vendored `libgit2-sys`, `heed`, `lmdb-master-sys`, `notify`, and build-heavy hashing/indexing support for functionality that can be replaced behind existing tool contracts.
- Inferred: retaining `syntect` but switching from `regex-onig` to `regex-fancy` removes native Oniguruma while preserving ADR-0009's syntax-highlighting dependency choice; `bincode` remains only for syntect embedded default syntax/theme packdump loading and must be explicitly narrowed in `deny.toml`.

## Documentation Decisions

- PRD: skipped. This is a dependency/security repair preserving existing user-facing `fffind`, `ffgrep`, Markdown rendering, and syntax highlighting behavior.
- RFC: skipped. Single surgical path is available: remove avoidable `fff-search`, use existing `rg`/Rust grep fallback, replace fffind internals locally, and switch syntect regex backend.
- ADR: skipped. ADR-0009 remains valid because `syntect` stays as the highlighting engine; ADR-0036 already records cargo-deny supply-chain gate. No public CLI/tool schema, persistence model, provider protocol, or architecture boundary changes.

## Dependency Strategy

1. Remove direct `fff-search` dependency.
   - Expected removals from lockfile: `fff-search`, `fff-grep`, `fff-query-parser`, `git2`, `libgit2-sys`, `heed`, `heed-types`, `heed-traits`, `lmdb-master-sys`, and transitives only retained by that subtree.
   - Search behavior stays through local `fffind`, external `rg` for fastest `ffgrep`, and current pure Rust `ffgrep` fallback.
2. Change `syntect` features from `regex-onig` to `regex-fancy` while keeping `default-syntaxes` and `default-themes`.
   - Expected removal from lockfile: `onig`, `onig_sys`, native Oniguruma build path.
   - Expected retention: `bincode` via `syntect` only.
3. Narrow `deny.toml` advisory ignore for `RUSTSEC-2025-0141` to the retained `syntect` packdump path only.
   - Remove `fff-search/heed` from reason.
   - State why retained: `syntect` default embedded syntax/theme loading currently requires `dump-load -> bincode`; removing `syntect` would reverse ADR-0009 and reduce highlighting coverage beyond this issue's surgical scope.

## Implementation Tasks

### 1. Update dependency declarations

- What: Remove `fff-search` from `[dependencies]`; switch `syntect` feature `regex-onig` to `regex-fancy`.
- Where: `Cargo.toml` dependency block.
- Why: Drops avoidable heavy/native search subtree and native Oniguruma while preserving supported highlighting.
- Acceptance criteria:
  - `Cargo.toml` has no `fff-search` entry.
  - `syntect` features are exactly `default-syntaxes`, `default-themes`, and `regex-fancy` unless tests prove a smaller/extra feature set is required.
- Guardrails:
  - Do not add replacement search/highlighting dependencies.
  - Do not introduce Cargo feature gates; repo convention keeps default CLI capabilities unconditional.
- Verification:
  - `cargo check`
  - `cargo tree -i syntect`

### 2. Replace FFF-backed `fffind` internals with local path search

- What: Rework `src/tools/fff.rs` into a local fffind implementation using existing filesystem dependencies and a small deterministic fuzzy matcher.
- Where: `src/tools/fff.rs`; `src/tools/runtime.rs` for removing `fff_search` shared state/debug fields if no longer needed.
- Why: Keeps provider tool name/schema/output while removing `fff-search` and its native/index DB dependency graph.
- Acceptance criteria:
  - `fffind` still supports `query`, `kind`, `path`, `limit`, and `offset`.
  - Results remain cwd-relative with `/` separators; directories end with `/`.
  - `path` filters are resolved through existing `fffind_path_filter` safety rules and scoped before pagination.
  - Metadata retains existing fffind keys: `engine`, `query`, `path`, `kind`, `limit`, `offset`, `matches_returned`, `total_matched`, `truncated`, and `index_ready`; set `engine` to `rust` or another explicit non-FFF value, and set `index_ready` to `true` for local synchronous search.
- Guardrails:
  - Do not weaken cwd/root containment or absolute-path policy.
  - Do not follow broad symlink escapes beyond existing path-resolution behavior.
  - Do not scan `target` or `.git` for default path search; use existing ignore/walk conventions where practical.
  - Do not preserve unused FFF cache/index structs after dependency removal.
- Verification:
  - `cargo test fffind`
  - `cargo test tools::tests::grep_search::fffind_path_filter_searches_filtered_universe_before_limit`

### 3. Remove FFF content-search adapter from `ffgrep`

- What: Delete the `ffgrep_fff_adapter` path and associated FFF content-search DTOs/tests; let `ffgrep` try bounded `rg` first, then current bounded Rust fallback.
- Where: `src/tools/grep.rs`, `src/tools/fff.rs`, `src/tools/tests/grep_search.rs`.
- Why: Removes `fff-search` content index dependency while keeping `ffgrep` functional and bounded.
- Acceptance criteria:
  - `ToolRuntime::ffgrep` no longer references `FffContentSearchRequest`, `FffContentSearchMode`, `GrepSearchOptions`, or `parse_grep_query` from `fff-search`.
  - Existing `rg` and Rust fallback tests still pass.
  - Obsolete FFF adapter deterministic/benchmark tests are deleted or rewritten to validate `rg`/fallback contracts instead.
- Guardrails:
  - Preserve cancellation checks, output byte/line bounds, timeout cleanup, stderr handling, and binary-file skip behavior.
  - Do not remove Rust fallback; `rg` remains optional at runtime.
  - Do not change provider-visible `ffgrep` JSON schema.
- Verification:
  - `cargo test ffgrep`
  - `cargo test grep_search`

### 4. Clean profiling/test-support references to `fff-search`

- What: Remove or rewrite diagnostic profiling harness sections that import/call `fff_search` directly.
- Where: `src/test_support/profile_harness.rs` imports and ignored benchmark functions around content-search and fffind benchmarking.
- Why: Test builds must compile without the removed crate; obsolete benchmarks must not reintroduce dependency pressure.
- Acceptance criteria:
  - `rg "fff_search|fff-search|FilePicker|SharedFrecency|GrepSearchOptions|parse_grep_query" src Cargo.toml` finds no live references except plan/changelog text if intentionally left.
  - Ignored benchmarks either target the new local fffind/rg/fallback implementation or are removed with no dangling helpers.
- Guardrails:
  - Do not delete unrelated profiling scenarios.
  - Do not keep dead imports/helpers.
- Verification:
  - `cargo test --no-run`
  - `rg "fff_search|fff-search" src Cargo.toml`

### 5. Validate highlighting after syntect backend change

- What: Keep `src/rendering/highlight.rs` API/behavior, but verify `regex-fancy` supports default syntax highlighting tests.
- Where: `src/rendering/highlight.rs`, `src/rendering/markup.rs` tests if expectations need precise update.
- Why: Removes native Oniguruma without dropping existing rendering behavior.
- Acceptance criteria:
  - Rust fenced code still emits at least one non-`FallbackCode` role.
  - Unknown or missing languages still fall back cleanly.
  - Budget overflow still bypasses highlighting.
- Guardrails:
  - Do not change persisted session content or provider payloads; rendering remains display-only.
  - Do not broaden highlighting scope or add new language-specific feature work.
- Verification:
  - `cargo test rendering`
  - `cargo test highlight_code`

### 6. Update lockfile and cargo-deny advisory rationale

- What: Regenerate `Cargo.lock` and narrow `deny.toml` `RUSTSEC-2025-0141` ignore reason.
- Where: `Cargo.lock`, `deny.toml`.
- Why: Makes dependency graph change intentional and supply-chain gate truthful.
- Acceptance criteria:
  - `cargo tree -i bincode --edges normal,build,dev` shows only the `syntect -> magi-code` path.
  - `cargo tree -i git2`, `cargo tree -i heed`, and `cargo tree -i onig` no longer show `magi-code` paths; absence/error is acceptable and should be reported.
  - `deny.toml` reason no longer names `fff-search/heed`; it explains retained `syntect` packdump path.
  - Lockfile diff is limited to `fff-search` removal subtree, `syntect` backend transitive changes, and necessary resolver fallout.
- Guardrails:
  - Do not globally suppress advisories beyond the narrowed retained path.
  - Do not add new `[bans.skip]` or broad source/license exceptions.
- Verification:
  - `cargo check` to regenerate/validate `Cargo.lock` after `Cargo.toml` edits; avoid broad `cargo update` unless resolver errors require a targeted update with rationale.
  - `cargo tree -i bincode --edges normal,build,dev`
  - `cargo tree -i fancy-regex --edges normal,build,dev`
  - `cargo tree | rg "git2|libgit2-sys|heed|lmdb-master-sys|onig|onig_sys"` should produce no dependency lines for those crates.
  - `cargo deny check --hide-inclusion-graph`

### 7. Final cleanup and full verification

- What: Remove dead imports, dead structs, dead helper functions, obsolete tests, and stale comments introduced by FFF removal; run focused then broad checks.
- Where: `src/tools/fff.rs`, `src/tools/grep.rs`, `src/tools/runtime.rs`, `src/test_support/profile_harness.rs`, `src/tools/tests/grep_search.rs`, `Cargo.toml`, `Cargo.lock`, `deny.toml`.
- Why: Prevents partial dependency removal from leaving dead code or misleading tests.
- Acceptance criteria:
  - No unused imports/exports or dead FFF adapter code remain.
  - Tool schemas for `fffind` and `ffgrep` are unchanged.
  - Lockfile changes correspond to dependency strategy.
- Guardrails:
  - Do not rename tools, JSON args, metadata keys other than `engine` value for fffind.
  - Do not alter unrelated provider, TUI, auth, session, or prompt behavior.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test rendering`
  - `cargo test tools`
  - `cargo test --no-run`
  - `cargo clippy --all-targets --all-features -- -D warnings`

## Risks / Unknowns

- Risk: Local fffind fuzzy ordering may differ from `fff-search`. Mitigation: preserve existing tests around relative paths, kind filtering, path scoping before limit, offset, and metadata; do not promise exact legacy rank order beyond deterministic matching.
- Risk: `regex-fancy` may classify some syntaxes differently than Oniguruma. Mitigation: rendering contract only requires readable highlighted/fallback output; run rendering tests and keep fallback path.
- Risk: Retained `bincode` still requires a RustSec ignore. Mitigation: narrow ignore to one path and document why retained. Future work can evaluate replacing `syntect` if fully removing `bincode` becomes mandatory.
- Risk: Removing FFF content index may reduce best-case `ffgrep` speed when `rg` is unavailable. Mitigation: `rg` is expected in this environment and Rust fallback remains bounded/correct; performance regression is acceptable for dependency/security objective unless measured otherwise.

## Ready For Implementation

YES
