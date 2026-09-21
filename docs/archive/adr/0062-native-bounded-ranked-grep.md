# ADR-0062: Native bounded ranked/raw `grep`

- **Status:** Accepted
- **Date:** 2026-08-29
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0038](0038-use-rg-first-ffgrep-with-rust-fallback.md); [tools and safety](../features/tools-and-safety.md); [`src/tools/grep/`](../../src/tools/grep/)
- **Supersedes:** ADR-0038 for content-search behavior

## Context

Content search is provider-facing code-search infrastructure. It must remain useful and deterministic when a repository contains many files, large files, binary data, malformed UTF-8, ignored paths, disappearing files, or traversal errors. It also needs pagination and diagnostics that distinguish a complete result set from a bounded partial scan.

The previous `rg`/Rust-fallback path exposed backend-dependent ordering and a small set of aggregate limits. It did not provide one native contract for ranked results, raw pagination, context accounting, output budgets, and workspace-walk omissions.

## Decision drivers

- Keep search fully in-process and credential-free; do not require an external `rg` process.
- Make provider-visible input and output contracts explicit and bounded.
- Keep raw pagination deterministic while allowing ranked results to prioritize useful code hits.
- Preserve cwd/path safety and the shared Git/P4-aware workspace traversal rules.
- Report partial scans without claiming that omitted files or matches were searched.

## Options considered

1. Keep external `rg` as the primary engine with a Rust fallback.
2. Use one native Rust engine with separate ranked and raw output modes.
3. Add a new content-search tool and leave the existing aliases and contract unchanged.

Option 2 is selected. A separate tool would duplicate the search boundary, while an external-first implementation would retain backend and process-management differences that this contract is intended to remove.

## Decision

`grep` uses the native engine under [`src/tools/grep/`](../../src/tools/grep/). The provider schema requires `patterns`, an OR list of 1–8 case-sensitive patterns. Each pattern is limited to 512 characters and 1,024 UTF-8 bytes; the list is limited to 4,096 UTF-8 bytes. Common brace and parenthesis mistakes are repaired when possible, and patterns that still fail to compile use literal matching. Runtime/session replay may also supply the legacy singular `pattern`; that compatibility form is not advertised in the provider schema and retains flat raw behavior.

The optional path defaults to the current working directory and is resolved through the existing grep absolute-path policy. Traversal uses the shared ignore and Perforce-aware workspace walker, with hidden and ignored paths plus `.git` and `target` excluded for recursive scans. Binary, special, and unreadable files are skipped when the error is recoverable. Walk errors and entries without a usable file type are counted as omissions rather than silently presented as a complete search.

### Bounds

- Each regular file contributes at most 4 MiB of searchable bytes.
- One invocation scans at most 128 MiB and 10,000 files.
- Cooperative cancellation is checked during traversal and line scanning; the search deadline is 10 seconds.
- Output is capped at 65,536 UTF-8 bytes.
- Primary excerpts are capped separately from context excerpts. All excerpts are UTF-8 safe and preserve a centered match when the primary line is shortened.
- Context is capped at 20 lines before and after each primary match. Context rows do not consume the primary pagination limit and may be omitted when the output cap is reached.

### Output modes and pagination

Ranked mode is the default. It retains at most five primary candidates per file, preferring `def-like`, then ordinary `match`, then `import` hits, with deterministic path/line ordering within the ranking. It emits `grouped_v1`: one path header per returned file, labeled primary rows (`[def-like]`, `[match]`, or `[import]`), and deduplicated context rows kept inside their file group.

Raw mode emits flat `raw_v1` rows in deterministic path/line order. Primary rows use `path:line:content`; context rows use `path-line-content`. `limit` and `offset` apply only to unique primary matching lines. Raw scans inspect one extra primary match as lookahead so `has_more` and `next_offset` can be reported without a second scan. Ranked pagination is computed from the bounded ranked candidate set.

### Partial-scan metadata

Metadata includes the selected mode and output format, returned primary and physical output counts, scan counts, byte counts, matcher adjustments/fallbacks, skipped binary/invalid-UTF-8/read-error counts, walk-error and omitted-entry counts, and the relevant limit flags. `truncation_reasons` identifies independent causes such as `deadline`, `scan_bytes`, `file_limit`, `file_bytes`, `read_errors`, `walk_errors`, `per_file`, `matches`, and `output_bytes`.

`scan_complete` is false when traversal or search budgets, recoverable read errors, or workspace omissions prevent a full scan. A raw lookahead stop is intentional: it can leave `scan_complete` true while `matches_seen_exact` is false. Incomplete scans do not advertise `has_more` or `next_offset`; output-only truncation is reported separately. Primary rows are preserved ahead of optional context when output space is tight.

## Consequences

The provider receives stable native search behavior without external search credentials or process failures. Ranked results intentionally differ from plain file order, while raw results are suitable for deterministic pagination. The five-hit ranked per-file cap and all byte, file, traversal, deadline, and output caps can omit useful results; metadata and TUI diagnostics make those limits visible. Legacy `pattern` callers continue to work through runtime/session replay, but new provider calls must use `patterns`.

`ffgrep` remains a dispatch alias for `grep`, and `fffind` remains the separate path-search alias for `find`. No FFF content-search dependency or adapter is part of the current architecture.

## Verification

Focused tests cover schema bounds and defaults, OR matching and line deduplication, ranked labels and per-file retention, raw ordering and pagination, context grouping and deduplication, UTF-8-safe excerpts, binary and ignore behavior, output accounting, and workspace-walk omissions. Before release, run:

```text
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet grep --lib
git diff --check
```
