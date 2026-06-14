# ADR-0034: Accept Deterministic `ffgrep` Contract for FFF Backend

- **Status:** Superseded by ADR-0038
- **Date:** 2026-06-09
- **Decision Maker:** Magi Metal
- **Related:** [FFF benchmarks](../features/fff-benchmarks.md); [FFF-backed ffgrep backend prototype plan](../plans/fff-ffgrep-backend-prototype-plan.md); [FFF integration plan](../plans/fff-integration-plan.md); [`src/tools/grep.rs`](../../src/tools/grep.rs); [`src/tools/fff.rs`](../../src/tools/fff.rs)
- **Supersedes:** None
- **Superseded by:** ADR-0038

> Superseded historical record: ADR-0038 defines current shipped `ffgrep` behavior as `rg` first with bounded Rust fallback and no `fff-search` dependency or FFF content-search backend.

## Context

At the time ADR-0034 was accepted, `ffgrep` used FFF first, then fell back to the previous `rg` behavior, then to the Rust regex walker when `rg` could not spawn. The FFF-backed content-search adapter remained crate-private and kept `fffind` path discovery separate.

Prototype evidence found two accepted contract divergences from exact `rg` output identity:

- `rg` traversal/output ordering can differ from FFF backend ordering or ranking.
- Context plus small `limit` can expose different visible lines because backend ordering, context expansion, flattening, and final limit application interact.

User direction accepted documenting a contract change instead of requiring exact `rg` traversal ordering or exact `rg` context-window visible-line identity. This decision is architecture-relevant because it defines provider-visible `ffgrep` behavior while preserving the tool name and schema.

## Decision Drivers

- Preserve provider-facing `ffgrep` name and input schema.
- Preserve cwd scoping, relative-path output, hard output bounds, metadata, and truncation signaling.
- Permit FFF backend replacement when safety and deterministic behavior pass, without treating incidental `rg` traversal order as contract.
- Keep `fffind` path discovery separate from `ffgrep` content search.
- Avoid claiming a production backend switch before implementation, tests, benchmarks, and release docs exist.

## Options Considered

### Option A: Require exact `rg` traversal and context+limit output identity

- Pros: Strictest compatibility with current implementation quirks.
- Cons: Blocks FFF replacement on incidental backend order; treats small-limit context windows as exact API behavior; loses performance path unless FFF mimics `rg` internals.

### Option B: Accept deterministic `ffgrep` visible contract independent of exact `rg` order

- Pros: Preserves useful provider contract while allowing FFF backend ordering/ranking; keeps safety and schema stable; makes context+limit differences explicit and testable.
- Cons: The backend switch can change which matching/context lines appear first for broad searches or small limits.

### Option C: Add a new FFF content-search tool instead of changing `ffgrep` backend contract

- Pros: Avoids any `ffgrep` behavior drift.
- Cons: Adds provider-visible schema/tool surface; duplicates content-search responsibilities; weakens `ffgrep` as the canonical content search tool.

## Decision

Chosen: **Accept deterministic `ffgrep` visible contract independent of exact `rg` order**.

FFF-backed `ffgrep` preserves the `ffgrep` tool name and schema while not preserving exact `rg` traversal order or exact `rg` context+small-limit visible-line identity.

Accepted contract:

- Output content remains newline-separated visible result lines in `path:line:content` form.
- `path` remains cwd-relative, slash-normalized, and scoped under runtime cwd; no absolute path leaks.
- `limit` remains a hard visible-line cap applied after backend ordering and context flattening.
- `context` may add before/after visible lines, but the exact visible subset may differ from current `rg` when ordering/ranking or small limits differ.
- Backend ordering must be deterministic for the same cwd, indexed state, query, path filter, context, and limit, but it need not match `rg` traversal order.
- Metadata continues to report engine, match counts where available, truncation, timeout/readiness, and safe diagnostic fields without matched content or absolute paths.
- FFF initialization/search failure must not remove current `rg`/Rust fallback safety path.
- `fffind` remains a separate path-discovery tool and does not become `ffgrep` content search.

This ADR documented the then-accepted and then-shipped FFF-first contract. It is superseded by ADR-0038 and no longer describes current production `ffgrep` behavior.

## Consequences

- **Positive:** FFF replacement can proceed against an intentional `ffgrep` contract instead of incidental `rg` ordering.
- **Positive:** Provider-visible safety requirements stay strict: schema, cwd-relative paths, bounded output, hard limit, and truncation metadata.
- **Positive:** Tests can target deterministic contract invariants instead of exact `rg` line identity in cases where backend order/context differs.
- **Negative:** Agents/users may see different first results for broad queries or context-heavy small-limit calls after the backend switch.
- **Negative:** Release documentation must call out ordering/context-window differences.
- **Follow-on constraints (historical):** Prototype tests, fallback tests, benchmark evidence, and README/user docs were expected to align with that now-superseded behavior.

## Implementation Impact

- **Tools:** Keep `ffgrep` schema stable. FFF backend work must emit cwd-relative `path:line:content`, apply hard visible limit after context flattening, preserve safe metadata/truncation, and keep `rg`/Rust fallback behavior available.
- **FFF service:** Content search may use backend-native ordering/ranking if deterministic. Do not force `rg` traversal emulation unless tests show nondeterminism or unsafe output.
- **Tests:** Replacement gates should assert accepted contract invariants, determinism, cwd scoping, hard limit, context inclusion bounds, metadata, and fallback behavior. Exact `rg` ordering/context-line identity is diagnostic evidence, not a blocker by itself.
- **Documentation (historical):** Feature/plan docs for that superseded implementation described production `ffgrep` as FFF-first with `rg`/Rust fallback. Current shipped docs follow ADR-0038 instead.
- **Migration/ops:** No config format, persistence model, or release behavior changes from this ADR alone.

## Verification

- **Automated:** Backend work must add/keep focused `ffgrep` contract tests for schema stability, cwd-relative output, hard visible limit, deterministic ordering, context flattening, metadata/truncation, and fallback behavior.
- **Manual:** Before release, compare representative `rg` and FFF searches and keep user-visible ordering/context differences documented in release notes or README updates.

## Notes

This decision accepts contract drift from current `rg` implementation details, not safety drift. Absolute path leaks, unbounded output, missing truncation metadata, schema changes, or hidden `fffind`/`ffgrep` conflation remain blockers.

## Status History

- 2026-06-09: Accepted.
- 2026-06-09: Implemented FFF-first production default with `rg`/Rust fallback after contract, fallback, documentation, and benchmark gates passed.
- 2026-06-14: Superseded by ADR-0038 after production `ffgrep` moved to `rg` first with bounded Rust fallback and no `fff-search` dependency or FFF content-search backend.
