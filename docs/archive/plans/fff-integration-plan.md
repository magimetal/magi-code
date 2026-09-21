# fff integration plan

## Objective

Add FFF-backed path search to magi-code in measured sequence. Implement only steps 1-2 first. User benchmarks production before optional steps 4-5.

## Observed source facts

- `Cargo.toml` is Rust 2024, one binary `magi-code`, blocking runtime dependencies only.
- Tool registry lives in `src/tools/capability.rs` (`ToolCapability`, `MVP_TOOL_CAPABILITIES`, provider JSON schema) and dispatch lives in `src/tools/mod.rs`.
- Tool argument structs and limits live in `src/tools/args.rs`; tool names/metadata labels live in `src/tools/contract.rs`.
- Current search implementation is `src/tools/grep.rs`; it keeps cwd scoping, `rg` first, Rust fallback, bounded output, 5s timeout, and metadata.
- User-visible tool docs live in `README.md` and `docs/features/tools-and-safety.md`.
- Visible tool metadata formatting lives in `src/tool_display.rs`; tool summaries also have tests in `src/output.rs`.
- Hook affected-path extraction includes `ffgrep` in `src/hooks/mod.rs`; new read-only path tool should be covered there too.
- TUI file autocomplete is eager `walkdir`/`ignore` collection in `src/tui/input/autocomplete_sources.rs`; rendering stays in `src/tui/render/prompt.rs`.
- FFF Rust crate evidence: `fff-search` exposes `FilePicker::new_with_shared_state`, `SharedFilePicker`, `FuzzySearchOptions`, `PaginationArgs`, `QueryParser`, and `FilePicker::{fuzzy_search,fuzzy_search_directories,fuzzy_search_mixed}`. Current crates.io latest observed: `fff-search = 0.9.3`.

## Non-goals for immediate implementation

- Do not replace `ffgrep` in steps 1-2.
- Do not add TUI autocomplete changes in steps 1-2.
- Do not persist FFF frecency/query databases in steps 1-2.
- Do not add public crate exports from `src/lib.rs`.
- Do not add async runtime or restructure provider/agent flow.
- Do not change `read`, `ffgrep`, shell, session replay, or provider continuation semantics.

## Sequence overview

1. Add crate-private FFF path search service keyed by canonical cwd.
2. Add new `fffind` tool for fuzzy path discovery using that service.
3. Benchmark production with user workload; decide whether FFF value justifies deeper integration.
4. Optional: make `ffgrep` use FFF content backend only after benchmark and accepted-contract gates pass.
5. Optional: use FFF for Mission Control file autocomplete only after benchmark gate passes.

## Step 1 — crate-private FFF search service

### What

Add a reusable, crate-private path search service that owns FFF indexes per canonical cwd and exposes a small API for path search.

### Where

- `Cargo.toml`
  - Add `fff-search = "0.9.3"`.
  - Let `Cargo.lock` update during implementation.
- `src/tools/mod.rs`
  - Add `mod fff;`.
  - Add `fff_search: Arc<fff::FffSearchService>` field to `ToolRuntime`.
  - Initialize service in `ToolRuntime::new_with_settings`.
  - Clone same service in `clone_for_cwd_with_subagent_depth` so subagent cwd changes reuse existing cwd-keyed indexes where safe.
  - Include service presence/cache count only as safe debug data if useful; no paths in debug output beyond existing cwd fields.
- `src/tools/fff.rs` (new)
  - Define `pub(super) struct FffSearchService`.
  - Define `pub(super) struct FffPathSearchRequest { cwd: PathBuf, query: String, path_filter: Option<PathBuf>, kind: FffFindKind, offset: usize, limit: usize, wait: Duration }`.
  - Define `pub(super) enum FffFindKind { Files, Directories, Mixed }`.
  - Define `pub(super) struct FffPathSearchResult { items: Vec<FffPathMatch>, total_matched: usize, truncated: bool, index_ready: bool }`.
  - Define `pub(super) struct FffPathMatch { relative_path: String, kind: FffPathKind }` and `FffPathKind::{File, Directory}`.
  - Internals: `Mutex<HashMap<PathBuf, Arc<FffIndex>>>` keyed by canonical cwd.
  - `FffIndex` owns `SharedFilePicker`, optional uninitialized shared frecency state, and FFF initialization result.
  - Use `FilePicker::new_with_shared_state(... FilePickerOptions { base_path: cwd.clone(), mode: FFFMode::Ai, ..Default::default() })`.
  - On search, wait for initial scan up to request wait duration with `shared_picker.wait_for_scan(wait)`.
  - Parse query through `QueryParser::default().parse(&request.query)`.
  - Dispatch to `fuzzy_search`, `fuzzy_search_directories`, or `fuzzy_search_mixed` with `FuzzySearchOptions { max_threads: 0, current_file: None, pagination: PaginationArgs { offset, limit }, ..Default::default() }`.
  - Normalize paths to slash-separated cwd-relative strings; directories end with `/` only in tool output layer, not stored path data.
  - Apply `path_filter` after FFF result normalization by retaining paths equal to or under the filter-relative prefix.

### Why

Single service prevents rebuilding FFF index on every `fffind` call. Cwd key keeps repo boundaries explicit and matches existing `ToolRuntime` cwd model.

### Acceptance criteria

- `src/tools/fff.rs` is crate-private; nothing new exported from `src/lib.rs`.
- `ToolRuntime` can create and clone without changing existing tests except intentional constructor field additions.
- First search against a cwd initializes one FFF picker; second search against same canonical cwd reuses it.
- Different canonical cwd creates a different index.
- Missing or failed FFF initialization returns actionable `ToolResult` failure through step 2, not panic.
- No durable files are written by magi-code for FFF in steps 1-2.

### Guardrails

- Keep runtime blocking/synchronous. FFF may spawn its own watcher/index threads; do not add tokio/async.
- Do not widen path access. All caller-provided paths must be resolved by existing `ToolRuntime` cwd/root policy before reaching the service.
- Do not persist frecency/query history yet. Avoid introducing `MC_HOME` cache writes until benchmark proves value.
- Do not use global statics for service state; keep tests isolated through `ToolRuntime` instances.
- Do not expose raw absolute result paths to provider-visible output.

### Verification

- `cargo check`
- `cargo test fffind`
- `cargo test tools`

### Rollback

- Remove `src/tools/fff.rs`.
- Remove `fff-search` from `Cargo.toml` and refresh `Cargo.lock`.
- Remove `fff_search` field and initialization/clone paths from `ToolRuntime`.

## Step 2 — `fffind` fuzzy path discovery tool

### Tool contract

Provider-facing name: `fffind`.

Description: `Fuzzy-search indexed repo-relative file and directory paths from cwd. Best for path discovery before read/edit/write. Relative paths are resolved under cwd; absolute path filters follow tools.fffind.absolute_paths.`

Input schema:

```json
{
  "type": "object",
  "properties": {
    "query": { "type": "string", "minLength": 1, "maxLength": 512 },
    "path": { "type": "string" },
    "kind": { "type": "string", "enum": ["files", "directories", "mixed"] },
    "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
    "offset": { "type": "integer", "minimum": 0 }
  },
  "required": ["query"],
  "additionalProperties": false
}
```

Defaults:

- `kind`: `files`
- `limit`: `50`
- `offset`: `0`
- `path`: none, meaning whole cwd
- scan wait: `1000ms` internal constant for initial index readiness

Output:

- `content`: newline-separated repo-relative paths. Directory results end with `/`.
- metadata:
  - `engine`: `fff`
  - `query`
  - `path`
  - `kind`
  - `limit`
  - `offset`
  - `matches_returned`
  - `total_matched`
  - `truncated`
  - `index_ready`

### What

Wire `fffind` through tool args, schema, dispatch, display metadata, docs, hooks, and tests.

### Where

- `src/tools/contract.rs`
  - Add `arg_key::QUERY` is already present; reuse it.
  - Add `arg_key::KIND` or `arg_key::MODE`? Use `KIND` to avoid overloading provider/model mode language.
  - Add `arg_key::OFFSET` already present; reuse it.
  - Add `tool_name::FFFIND = "fffind"`.
  - Add display labels `KIND`, `TOTAL_MATCHED`, `INDEX_READY` if absent.
  - Add metadata keys `TOTAL_MATCHED`, `INDEX_READY` if absent.
  - Add summary label for returned path count if `src/output.rs` needs it.
- `src/tools/args.rs`
  - Add constants:
    - `FFFIND_DEFAULT_LIMIT: usize = 50`
    - `FFFIND_MAX_LIMIT: usize = 200`
    - `FFFIND_DEFAULT_WAIT_MS: u64 = 1000`
  - Add `FffindArgs { query: String, path: Option<String>, kind: Option<FffindKindArg>, limit: Option<usize>, offset: Option<usize> }` with `#[serde(deny_unknown_fields)]`.
  - Add `FffindKindArg` serde lowercase enum: `Files`, `Directories`, `Mixed`.
  - `validate()` trims query, rejects empty/query > 512, rejects limit 0 or > 200, accepts offset 0+.
- `src/tools/capability.rs`
  - Add `ToolCapability::Fffind`.
  - Increase `MVP_TOOL_CAPABILITIES` from 9 to 10 and place `Fffind` adjacent to `Ffgrep`.
  - Add canonical name, description, provider schema, and no aliases.
- `src/tools/mod.rs`
  - Import `FffindArgs`.
  - Add `ToolSettings.fffind` using same absolute-path settings macro.
  - Add `fffind_absolute_paths` field and constructor/clone/debug wiring.
  - Add dispatch arm: parse `FffindArgs`, validate, call `self.fffind(args)`.
- `src/tools/fff.rs`
  - Add `impl ToolRuntime { pub(super) fn fffind(&self, args: FffindArgs) -> anyhow::Result<ToolResult> { ... } }` or keep runtime-facing wrapper in `src/tools/mod.rs` and service-only logic in `fff.rs`.
  - Resolve optional `path` with `resolve_existing_with_policy(&path, self.fffind_absolute_paths, "tools.fffind.absolute_paths")`.
  - Require `path` to resolve to a directory; if file, return error `fffind path must be a directory`.
  - Convert resolved path to cwd-relative prefix for service filter.
  - Build `ToolResult { tool_name: "fffind", success: true, content, metadata, display: default }`.
- `src/tool_display.rs`
  - Add metadata block for `ToolCapability::Fffind`: `QUERY`, optional `PATH`, `KIND`, `LIMIT`, `OFFSET`, `ENGINE`, `TOTAL_MATCHED`, `TRUNCATED`, `INDEX_READY`.
  - Add tests near `formats_ffgrep_skill_and_parallel_subagents_metadata`.
- `src/output.rs`
  - Add summary label for `fffind`, e.g. `fffind <query>` with safe metadata only.
  - Test redaction and label behavior alongside `write_and_ffgrep_summaries_use_safe_metadata`.
- `src/hooks/mod.rs`
  - Add `fffind_absolute_paths` to `HookPathPolicies`.
  - Add `fffind` to affected-path mapping as read target from `request.path` using existing `AffectedPathResolution::Existing`.
  - Add/extend tests that absolute path opt-out nulls `fffind` affected path like `ffgrep`.
- `README.md`
  - Update feature table wording if needed: safe-by-default tools now include bounded fuzzy path discovery.
- `docs/features/tools-and-safety.md`
  - Add `fffind` row.
  - Add short JSON example.
  - State `fffind` is read-only and output is bounded.
  - Add `tools.fffind.absolute_paths` to path settings sentence.
- `Cargo.lock`
  - Update via Cargo, not manual editing.

### Why

Agents currently use `ffgrep` for both content search and path discovery. `fffind` gives typo-tolerant, ranked path discovery without forcing content grep or recursive read attempts.

### Acceptance criteria

- Provider tool schema includes `fffind` with required `query` and bounded args.
- Runtime dispatch accepts `fffind` and rejects unknown fields, blank query, limit 0, limit > 200, nonexistent `path`, file `path`, and absolute `path` when `tools.fffind.absolute_paths = false` and target is outside cwd.
- Results are cwd-relative, slash-normalized, stable enough for tests, and never absolute.
- `kind = files` returns files; `kind = directories` returns directories with `/` in output; `kind = mixed` can return both.
- `limit` and `offset` control pagination.
- Metadata reports engine, returned count, total matched count, truncation, and index readiness.
- Visible tool block and output summary include safe metadata and redact credential-shaped query/path text through existing redaction helpers.
- Docs list `fffind`, input shape, read-only behavior, output bounds, and absolute-path setting.
- Existing `ffgrep` tests keep passing unchanged.

### Guardrails

- `fffind` must not mutate files, settings, cache, sessions, or auth.
- Do not route `fffind` through shell, `rg`, or hooks beyond existing before/after hook lifecycle.
- Do not include FFF internal debug dumps, absolute paths, thread ids, or watcher errors in provider-visible success output.
- Do not change `ffgrep` semantics in this step.
- Keep output bounded by `limit`; no extra full index dump in metadata.

### Tests to add/update

- `src/tools/mod.rs`
  - `tool_settings_absolute_paths_default_omitted_and_false_values` includes `fffind`.
  - `fffind_rejects_empty_query_and_invalid_limit`.
  - `fffind_returns_fuzzy_relative_file_paths` using temp files `src/lib.rs`, `docs/readme.md`.
  - `fffind_directory_kind_returns_directory_paths_with_slash`.
  - `fffind_mixed_kind_returns_files_and_directories`.
  - `fffind_path_filter_scopes_results_to_directory`.
  - `fffind_rejects_outside_absolute_path_when_disabled`.
- `src/tool_display.rs`
  - `formats_fffind_metadata`.
- `src/output.rs`
  - `fffind_summary_uses_safe_metadata`.
- `src/hooks/mod.rs`
  - `affected_path_values_include_fffind_read_target`.
  - Existing absolute-path opt-out test includes `fffind`.

### Verification commands

```bash
cargo fmt --check
cargo check
cargo test fffind
cargo test tools
```

If dependency compile fallout appears, run:

```bash
cargo test tool_display
cargo test hooks
cargo test foundation
```

### Rollback

- Remove `fffind` capability, args, dispatch, settings, docs, tests, hook mapping, and display summary changes.
- Remove `fff-search` if step 1 service becomes unused.
- `cargo check` must show no dead imports/exports after rollback.

## Step 3 — production benchmark gate

### What

User benchmarks steps 1-2 in production before deeper integration.

### Where

- Installed/local `magi-code` binary with steps 1-2.
- Same production repos where path search latency currently hurts.
- Optional local notes in `docs/plans/fff-integration-benchmark-notes.md` only if user wants repository artifact later.

### Why

FFF value depends on long-running process reuse, repo size, filesystem watcher cost, memory, and query accuracy. Deeper integration should be measured, not assumed.

### Benchmark handoff

Run a release build:

```bash
cargo build --release
```

Suggested benchmark cases:

1. Cold first `fffind` call in large repo: query common filename stem.
2. Warm repeated `fffind` calls: 20-50 queries against same cwd.
3. Path typo queries: misspelled filename/module names.
4. Directory queries: `kind=directories` and `kind=mixed`.
5. Path-filtered queries: `path=src`, `path=docs`.
6. Long session behavior: check RSS/thread count after repeated calls and cwd changes.
7. Compare agent task quality: same prompt with old `ffgrep` path discovery vs new `fffind` first.

Capture:

- cold latency
- warm p50/p95 latency
- top-10 result relevance
- memory delta after first index and after 30 minutes
- CPU spike during initial scan
- any watcher/file descriptor warnings
- agent token savings from fewer failed reads/greps

### Gate before step 4

Proceed to step 4 only if:

- Warm `fffind` is materially faster or more accurate than current path-discovery workflow on production repos.
- Cold index cost is acceptable for interactive CLI/TUI use.
- Memory and thread growth stay acceptable across typical cwd changes.
- User confirms content search should be benchmarked against FFF backend.
- `ffgrep` replacement work targets [ADR-0034](../adr/0034-accept-deterministic-ffgrep-contract-for-future-fff-backend.md): deterministic `path:line:content`, cwd-relative paths, hard visible limit after context flattening, safe metadata/truncation, stable schema, and documented order/context-window caveats.

### Gate before step 5

Proceed to step 5 only if:

- FFF index memory/thread cost is acceptable while Mission Control stays open.
- Warm path search is fast enough for autocomplete refresh without keypress lag.
- User confirms replacing eager startup file enumeration is desired.

## Step 4 — optional FFF backend for `ffgrep`

### What

Make `ffgrep` optionally use FFF content search while preserving accepted `ffgrep` contract, safety, and fallback behavior. Exact `rg` traversal order and exact `rg` context+small-limit visible-line identity are not required by ADR-0034.

### Where

- `src/tools/grep.rs`
  - Add FFF backend path before or after `rg` only behind explicit decision from benchmark and ADR-0034 accepted-contract verification.
  - Preserve output format `path:line:content`, cwd-relative paths, hard visible limit after context flattening, safe metadata/truncation, and deterministic ordering for the same cwd/index/query/path/context/limit.
- `src/tools/fff.rs`
  - Add content search API only after step 3 approves.
- `src/tools/args.rs`
  - Add only minimal settings if needed; prefer no schema change to `ffgrep` unless benchmark requires mode selection.
- `src/tools/capability.rs`
  - Keep `ffgrep` schema stable unless explicitly approved.
- `docs/features/tools-and-safety.md`, `README.md`
  - Document engine behavior and any new setting.
- `src/tools/mod.rs`, `src/tool_display.rs`, `src/output.rs`
  - Preserve metadata keys: `engine`, `matches_returned`, `truncated`, `timed_out`, `files_scanned` where available.

### Why

Content search is higher blast radius than path discovery because agents rely on bounded line output, context, and metadata. It needs benchmark proof, accepted-contract tests, and release documentation before default switch.

### Acceptance criteria

- Existing `ffgrep` tests pass unchanged or with intentional engine metadata update.
- `ffgrep` still returns bounded provider-visible output.
- `path`, `limit`, `context`, cwd scoping, absolute-path opt-out, unreadable/binary-file skip, timeout/truncation semantics, and safe metadata remain documented and tested.
- Ordering is deterministic for the same cwd/index/query/path/context/limit; exact `rg` traversal order is diagnostic only.
- Context+small-limit visible output is deterministic and bounded; exact `rg` visible-line identity is diagnostic only.
- `rg` fallback or Rust fallback remains available if FFF init/search fails.
- README/tool docs and release notes are updated before any default backend switch ships.

### Guardrails

- No schema break without user approval.
- No removal of `rg`/Rust fallback in same change.
- No unbounded content indexing output.
- No provider-visible absolute paths.
- Do not conflate `fffind` path discovery with `ffgrep` content search.

### Verification

```bash
cargo fmt --check
cargo check
cargo test ffgrep
cargo test tools
cargo test hooks
```

## Step 5 — optional FFF-backed TUI autocomplete

### What

Use the step 1 service to provide Mission Control file/path autocomplete without eager walking every file at TUI startup.

### Where

- `src/tui/input/autocomplete_sources.rs`
  - Replace or augment `tui_file_autocomplete_candidates` with FFF-backed candidate source after benchmark gate.
  - Keep `walkdir`/`ignore` implementation as fallback if FFF unavailable or disabled.
- `src/tui/mod.rs`
  - Pass safe service handle/cwd data without serializing display state.
- `src/tui/state/*`
  - Keep autocomplete state display-only.
- `src/tui/render/prompt.rs`
  - No semantic change except result labels if needed.
- `docs/features/mission-control-tui.md`, `docs/features/configuration.md`
  - Document any setting if fallback/enable behavior becomes configurable.

### Why

Current autocomplete eagerly scans up to 10,000 entries and stores up to 2,000 candidates. FFF can make candidate refresh fuzzy and index-backed if production data shows it is safe.

### Acceptance criteria

- Mission Control startup does not block on full file tree walk when FFF path autocomplete is enabled.
- Autocomplete candidates remain cwd-relative slash-normalized regular files unless explicit directory support is approved.
- Gitignore behavior remains equivalent or explicitly documented if FFF differs.
- TUI state remains display-only and is not serialized into sessions or provider payloads.
- Existing TUI autocomplete tests still cover symlink, gitignore, dotfile, and limit behavior; new FFF tests cover fuzzy candidate source.

### Guardrails

- No unbounded channel/event buffers.
- No provider/session payload changes.
- No critical event loss.
- No file contents in autocomplete candidates.

### Verification

```bash
cargo fmt --check
cargo check
cargo test autocomplete
cargo test tui
```

## Implementation handoff for next subagent

Implement steps 1 and 2 only.

### Edit order

1. Add `fff-search = "0.9.3"` to `Cargo.toml`; let Cargo update lockfile.
2. Add `src/tools/fff.rs` service with crate-private API and unit-testable result structs.
3. Extend `ToolRuntime` fields/settings/clone/debug in `src/tools/mod.rs`.
4. Add `FffindArgs` and constants in `src/tools/args.rs`.
5. Add `fffind` names/labels/metadata in `src/tools/contract.rs`.
6. Add `ToolCapability::Fffind` schema/description in `src/tools/capability.rs`.
7. Wire `dispatch_inner` to `self.fffind(...)`.
8. Add hook affected-path mapping in `src/hooks/mod.rs`.
9. Add display and output summary handling in `src/tool_display.rs` and `src/output.rs`.
10. Update `docs/features/tools-and-safety.md` and `README.md`.
11. Add tests listed in step 2.
12. Run verification commands and fix compile/test fallout only inside step 1-2 scope.

### Done when

- `fffind` appears in provider tool definitions.
- `fffind` can find `src/lib.rs` in repo from fuzzy query.
- Existing tools keep behavior.
- Docs describe new user-visible tool.
- Verification commands pass or failures are reported with exact output.

## Risks / unknowns

- `fff-search` dependency may increase compile time and binary size; benchmark must include build/release impact if that matters.
- FFF default watcher/index behavior may differ from current gitignore/symlink assumptions; step 2 tests must catch provider-visible path leaks.
- FFF API names can drift; implementation subagent must confirm docs.rs for pinned version during coding.
- Initial index warmup can make first result partial or slower; metadata must expose `index_ready` so failures are explainable.
- No eviction in step 1 means many cwd changes keep indexes until process exit. Accept for initial production benchmark; revisit only if user observes memory issue.

## Documentation decision

- PRD: skipped. Internal sequencing artifact only; no new product surface.
- ADR: [ADR-0034](../adr/0034-accept-deterministic-ffgrep-contract-for-future-fff-backend.md) records the accepted future `ffgrep` contract for optional FFF backend replacement. Earlier steps 1-2 still stay inside established tool architecture and add no public crate API.
- RFC: skipped; sequence already chosen, optional steps gated by benchmark.
