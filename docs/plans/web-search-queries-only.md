# Plan: Remove singular `web_search.query`

## Objective

Make `web_search` accept exactly one input shape for search terms: non-empty `queries: string[]`, with one array item for single-query searches. Remove singular `query` handling from schema, deserialization, normalization, prompts, tests, and current user-facing tool documentation. Preserve EXA transport, batching, limits, filters, display metadata, and blocking runtime architecture.

## Scope and observed state

- `src/tools/args.rs:517-602` defines `WebSearchArgs` with optional `query` and `queries`; validation currently supports both, including duplicate normalization, and `normalized_queries()` branches between fields.
- `src/tools/capability.rs:268-279` exposes both properties but does not require either explicitly; runtime validation enforces the effective requirement.
- `src/tools/exa.rs:754-836` contains single-query tests using `query`; later tests already use `queries` arrays for batching and cancellation.
- `src/tool_display.rs:486-501,742-756,816-833` has web-search display paths that still inspect singular `query` before `queries`.
- `src/output/renderers/cli.rs:859-887` contains web-search summary tests with singular `query`.
- `prompts/tools/web_search.md:1-10` documents optional `query` and `queries`.
- `evals/magi-code-evals/cases/web_search/basic.ron:3-51` contains single-query wording and a duplicate `query`/`queries` compatibility case.
- `docs/features/tools-and-safety.md:28` documents `query` or `queries`.
- `src/tools/contract.rs:24-25` defines shared `QUERY` and `QUERIES` keys; `QUERY` remains required by other tools (`find`, `code_search`, `repo_map`) and must not be deleted globally.

## Tasks

### 1. Replace `WebSearchArgs` contract and normalization

**What:** Remove `query` field and implement validation around one `queries` vector. Trim each item, reject absent/empty arrays and empty items, enforce 1–5 items and 1–512 characters per item, then make `normalized_queries()` return the validated `queries` directly (or equivalent non-optional representation).

**Where:** `src/tools/args.rs:517-602`, `WebSearchArgs::{validate,normalized_queries}`.

**Why:** Enforces one canonical runtime shape and eliminates singular-query compatibility code and dead branching.

**Acceptance criteria:**
- `WebSearchArgs` deserializes `queries` only for web search; `query` is rejected by `deny_unknown_fields`.
- Validation rejects missing `queries`, empty arrays, whitespace-only items, over-limit arrays, and over-limit items.
- Validation trims valid items and preserves order.
- `normalized_queries()` cannot produce a query from singular input and returns all validated array items.
- Existing `numResults`, content, recency, and domain validation remains unchanged.

**Guardrails:** Do not change `CodeSearchArgs`, `FindArgs`, `RepoMapArgs`, shared `arg_key::QUERY`, EXA request limits, batching order, or runtime architecture.

**Verification:** Add/update focused `WebSearchArgs` validation tests near existing tool argument tests or `src/tools/exa.rs` tests; assert singular `query` deserialization fails and valid one-item/multi-item arrays pass.

### 2. Update provider schema and prompt source

**What:** Remove `query` property from `WebSearch` provider schema and make `queries` required. Update bundled tool prompt to state that single searches use a one-item `queries` array.

**Where:** `src/tools/capability.rs:268-279`; `prompts/tools/web_search.md:1-10`.

**Why:** Provider-visible contract must match runtime contract so models stop emitting rejected singular arguments.

**Acceptance criteria:**
- Web-search schema properties contain `queries` and no `query`.
- Schema marks `queries` required and retains `minItems: 1`, `maxItems: 5`, item length bounds, and existing optional filters.
- Prompt has no web-search argument entry for singular `query`; wording gives one-item array example/meaning without duplicating unrelated schemas.
- Existing description synchronization test remains passing.

**Guardrails:** Do not remove `query` from schemas for `code_search`, `find`, or `repo_map`; do not alter provider tool name or schema for other fields.

**Verification:** Run focused capability tests, including `descriptions_match_bundled_markdown_sources` and provider-parameter schema assertions; inspect generated WebSearch JSON for required `queries` and absent `query`.

### 3. Migrate display and renderer handling

**What:** Make pending labels, tool detail blocks, and summary metadata derive web-search query text/count from `queries` only. Preserve existing bounded output and metadata behavior.

**Where:** `src/tool_display.rs:486-501,742-756,816-833`; `src/output/renderers/cli.rs:859-887` and related tests.

**Why:** Singular fallback paths are dead after schema removal and could keep stale compatibility behavior alive in local display code.

**Acceptance criteria:**
- Web-search display code no longer reads `arg_key::QUERY`.
- One-item arrays produce existing useful label/detail output; multi-item arrays preserve query count.
- Code-search display continues using `arg_key::QUERY`.
- Existing display tests use `queries: ["..."]` for web search and remain bounded/redacted.

**Guardrails:** Keep query text redaction, metadata keys, result/truncation fields, and code-search display behavior unchanged.

**Verification:** Run focused renderer/display tests covering pending summaries and formatted web-search blocks.

### 4. Migrate runtime, eval, and user-facing documentation tests

**What:** Replace web-search test payloads and eval instructions with `queries` arrays; delete duplicate singular/dual-input compatibility coverage; update current feature documentation.

**Where:** `src/tools/exa.rs` web-search tests around lines 754-836 and all remaining web-search test payloads; `src/output/renderers/cli.rs` tests; `evals/magi-code-evals/cases/web_search/basic.ron:3-51`; `evals/magi-code-evals/README.md:460` if wording requires clarification; `docs/features/tools-and-safety.md:28`.

**Why:** Tests, eval guidance, and docs are provider/user-visible contract artifacts. Stale singular examples would reintroduce removed behavior or make eval failures ambiguous.

**Acceptance criteria:**
- Every `web_search` test invocation uses `{"queries":[...]}`; one-query cases use one array element.
- Missing-key/error tests still exercise web search with valid array-shaped input, so failures remain about credentials rather than argument parsing.
- Eval single-query instruction explicitly requests a one-item `queries` array; duplicate normalization case is removed or replaced with a non-empty-array/shape case.
- Feature documentation says `queries` is required, accepts 1–5 strings, and single searches use one item.
- Search finds no web-search-specific singular `query` payloads or compatibility wording; singular `query` remains only where it belongs to other tools or historical records intentionally excluded from migration.

**Guardrails:** Do not rewrite historical changelog or completed planning artifacts merely to erase historical behavior; do not alter code-search query semantics; do not add compatibility aliases.

**Verification:** Run eval case loader/unit tests if available, focused production tests, and repository searches scoped to web-search surfaces.

### 5. Remove dead singular-query symbols and verify complete contract alignment

**What:** Re-run references for `WebSearchArgs.query`, web-search singular fallbacks, and duplicate compatibility validation. Remove any imports/helpers/test fixtures made unused by migration.

**Where:** `src/tools/args.rs`, `src/tools/capability.rs`, `src/tools/exa.rs`, `src/tool_display.rs`, `src/output/renderers/cli.rs`, prompt/eval/docs paths above.

**Why:** Prevents dead code and ensures schema, runtime, display, prompt, tests, and docs expose one contract.

**Acceptance criteria:**
- No production web-search path accepts, normalizes, displays, or documents singular `query`.
- No unused imports, constants, or helpers result.
- `cargo fmt --check`, `cargo check`, focused tests, and full test suite pass.

**Guardrails:** Keep changes surgical; no new dependency, async conversion, transport change, or broad search-tool refactor.

**Verification:** `cargo fmt --check`; focused `cargo test tools::...` / display tests selected by implementation; `cargo check`; `cargo test --quiet`; optionally `cargo clippy -- -D warnings` for final Rust hygiene.

## Documentation governance

- PRD: skipped. This is a narrow contract cleanup/restoration within existing EXA search behavior, not a new user-facing capability or domain.
- ADR: skipped. Existing ADR-0024 already records direct EXA REST architecture; no transport, persistence, dependency, or runtime architecture decision changes.
- RFC: skipped. One obvious migration path; no unresolved design alternatives remain.

## Risks and assumptions

- **Observed:** Current runtime deliberately supports singular input and duplicate normalization; removing it is an intentional breaking provider-tool schema change requested by the user.
- **Inferred:** Existing provider callers will follow the updated schema/prompt; no persisted web-search argument migration is required because tool calls are provider-generated JSON and the request explicitly removes compatibility.
- **Risk:** External callers sending old `query` receive validation/schema failure. Accepted because singular input removal is objective; no alias should be retained.
- **Risk:** Display code may have separate summary/detail paths not found by initial search. Final scoped search and compilation must catch missed field references.
- **Unknown:** Whether eval integration test commands are enabled in default workspace verification; use repository-local eval test target if present, otherwise report skipped with reason.
