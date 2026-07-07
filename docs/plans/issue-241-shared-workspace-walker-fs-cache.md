# Issue 241: Shared Workspace Walker + fs_cache Layer

## Objective

Build shared file-system traversal primitives for built-in tools: a gitignore-aware workspace walker plus in-memory directory listing cache. Route `find`, fallback `grep`, `repo_map`, and directory-listing `list_files` through shared layer without changing tool output formats, cwd/root safety, or synchronous runtime model.

## Evidence

Observed:

- `src/tools/find.rs` owns `FindSearchService`, stored as `ToolRuntime.path_search: Arc<find::FindSearchService>`, and currently builds `ignore::WalkBuilder` in `collect_path_matches`.
- `src/tools/grep.rs` primary path shells to `rg`; only Rust fallback walks recursively today via `walkdir::WalkDir` and reads file contents directly.
- `src/tools/repo_map.rs` builds its own `ignore::WalkBuilder`, applies broader generated/vendor dir skips, and preserves cancellation by checking every `WALK_CANCEL_INTERVAL = 32` entries.
- `src/tools/list_files.rs` uses `std::fs::read_dir()` for single-directory listings and returns sorted names plus file/directory counts.
- `src/tools/runtime.rs` is `Clone`, uses shared `Arc` fields, and clone path preserves shared state through `clone_for_cwd_with_subagent_depth`.
- `src/tools/fs.rs` owns existing path resolution and cwd/root policy (`ExistingPathPolicy`) used by all target tools.
- `src/tools/mod.rs` keeps one module per tool; shared `workspace` / `fs_cache` modules fit current layout.

Inferred:

- Best integration seam is inside `ToolRuntime`: `fs_cache: Arc<fs_cache::FsCache>` plus `workspace_walker: Arc<workspace::WorkspaceWalker>` shared across clones. Walker receives the shared cache and records directory listing snapshots while it traverses.
- `FindSearchService` should either take a walker in `path_search(...)` or hold `Arc<WorkspaceWalker>`; simpler low-risk route is passing walker and cache from `ToolRuntime::find` into request/service call.
- `fs_cache` should cache directory listings only; content reads remain uncached to avoid stale provider-visible file content and mutation invalidation complexity.
- AGENTS.md discovery can be emitted in `WorkspaceWalkResult` without wiring into instruction loading in this issue; consumers may ignore field until later work.

Unknown:

- Existing instruction/skill AGENTS.md discovery path may later consume walker discoveries, but current issue acceptance only requires walker to surface them.
- Exact TTL default is not specified. Plan uses small process-safety default (`Duration::from_secs(2)`) with constructor override for tests.

## Documentation Decision

- PRD: skipped. Issue defines internal infrastructure and compatibility-preserving tool behavior; no new user-facing product scope beyond existing tool outputs.
- RFC: skipped. Issue supplies chosen approach: shared walker + mtime-keyed TTL listing cache using existing deps; no unsettled alternatives.
- ADR: skipped for this plan artifact. Change is an internal module boundary under existing synchronous tool architecture; create ADR only if implementation expands into persistent indexing, cross-process cache, or instruction-loading semantics.

## Phased Implementation

### Phase 1 — Add shared module surfaces

#### 1. Register shared modules

What: Add shared modules and exports for workspace walking and directory listings cache.

Where:

- `src/tools/mod.rs`
  - Add `mod workspace;`
  - Add `mod fs_cache;`
- New file `src/tools/workspace.rs`
- New file `src/tools/fs_cache.rs`

Why: Centralizes filesystem scanning primitives under existing tool subsystem, keeping tool-only safety and blocking runtime local to `src/tools`.

Acceptance criteria:

- New modules compile without public crate exports.
- No provider-visible tool schema or output changes.
- No new dependency in `Cargo.toml`; use existing `ignore` crate.

Guardrails:

- Do not introduce async runtime, background indexer, persistent cache, or global static state.
- Do not move path authorization out of `ToolRuntime::resolve_existing_path` / `ExistingPathPolicy`.
- Do not widen absolute path settings for any consumer.

Verification:

```bash
cargo check
```

#### 2. Add `WorkspaceWalker` API

What: Implement one gitignore-aware walker wrapper around `ignore::WalkBuilder` with configurable dir skips, file/dir filtering, cancellation cadence, AGENTS.md discovery, and mandatory directory-listing cache warm-up.

Where: `src/tools/workspace.rs`

Suggested API:

```rust
pub(super) struct WorkspaceWalker;

pub(super) struct WorkspaceWalkOptions<'a> {
    pub root: &'a Path,
    pub include_files: bool,
    pub include_dirs: bool,
    pub skip_dirs: &'a [&'a str],
    pub cancel_interval: usize,
}

pub(super) struct WorkspaceWalkEntry {
    pub path: PathBuf,
    pub file_type: std::fs::FileType,
}

pub(super) struct WorkspaceWalkResult {
    pub entries: Vec<WorkspaceWalkEntry>,
    pub agents_files: Vec<PathBuf>,
}
```

Details:

- Build walker with `WalkBuilder::new(options.root).standard_filters(true)`.
- Use `filter_entry` to skip any directory whose file name matches `options.skip_dirs`.
- Preserve ignore crate standard filters for project/global gitignore and hidden/generated defaults already used by current `find` / `repo_map` behavior.
- Omit root itself from returned entries unless explicitly needed; current consumers skip root.
- Capture `AGENTS.md` path whenever entry file name is exactly `AGENTS.md`, regardless of consumer include filters; keep discovery sorted by traversal order or deterministic path sort.
- Call `cancellation.check()?` every `cancel_interval` entries when cancellation is provided. Use `Option<&AgentCancellation>` so `find` can run without forced cancellation plumbing.
- Continue past unreadable/errored entries like current walkers (`filter_map(Result::ok)` behavior).
- Accept shared `&FsCache` or have `WorkspaceWalker` own `Arc<FsCache>`. During traversal, record each successful entry into a pending listing bucket keyed by parent directory. At directory boundary/end of walk, publish listing snapshot to `FsCache` with parent directory mtime. This makes every walker consumer warm shared directory-listing cache without caching file contents.
- Keep `ignore::WalkBuilder` as authoritative filter. Cache warm-up records only entries that survived ignore/skip filtering, matching what tool walkers should see.

Why: One traversal implementation removes duplicated walker setup, gives future AGENTS.md consumers one scan product, and makes `fs_cache` shared by recursive walk consumers plus direct directory listing consumers.

Acceptance criteria:

- `ignore::WalkBuilder` is only recursive walker used by target Rust paths after integration (`walkdir::WalkDir` removed from `grep.rs`).
- Walker respects `.gitignore` and global ignore via `standard_filters(true)`.
- Walker returns `AGENTS.md` discoveries from same pass as entries.
- Walker populates `FsCache` directory listings for visited directories, keyed by directory mtime and TTL.
- Consumers can choose `find` skip set (`.git`, `target`) or `repo_map` skip set (`.git`, `target`, `node_modules`, `.venv`, `dist`, `build`).
- Cancellation behavior can match repo_map's every-32-entry check.

Guardrails:

- Do not canonicalize or authorize paths in walker; caller must pass already resolved safe root.
- Do not read file contents in walker.
- Do not apply source-language or grep pattern filtering inside walker.
- Do not expose walker outside `src/tools` unless a concrete consumer requires it.
- Do not let cache snapshots bypass ignore filtering for walker results; cache is an optimization/artifact, not source of authorization.

Verification:

- Unit test: gitignore-filtered file is absent from `WorkspaceWalkResult.entries`.
- Unit test: `AGENTS.md` inside walk root appears in `agents_files` while normal entries still returned.
- Unit test: configured skip dirs exclude `target` and `node_modules` only when listed.
- Unit test: walk over directory warms `FsCache`; immediate `list_directory` cache lookup for same directory returns hit with visible entries only.

### Phase 2 — Add directory listing cache

#### 3. Implement `FsCache`

What: Add in-memory, thread-safe, TTL-protected directory listings cache keyed by canonical directory path plus directory mtime.

Where: `src/tools/fs_cache.rs`

Suggested API:

```rust
pub(super) struct FsCache {
    ttl: Duration,
    entries: Mutex<HashMap<FsCacheKey, CacheEntry>>,
}

#[derive(Clone)]
pub(super) struct DirectoryListingEntry {
    pub name: String,
    pub path: PathBuf,
    pub file_type: std::fs::FileType,
    pub mtime: Option<SystemTime>,
    pub size: u64,
}

pub(super) struct DirectoryListing {
    pub entries: Vec<DirectoryListingEntry>,
    pub cache_hit: bool,
}
```

Details:

- Key by `(canonical_dir_path, dir_modified_time)` where `dir_modified_time` is read from `fs::metadata(dir)?.modified()?`.
- Store only listing metadata: name, full path, file type, entry mtime, size. No file content, no file text, no parsed symbols.
- TTL is safety net checked against `Instant` stored at insert time; expired entries miss even if directory mtime unchanged.
- Use `Arc<Mutex<FsCache>>` or `FsCache { inner: Mutex<_> }` wrapped in `Arc` by runtime. Keep lock held only around map lookup/update; perform `read_dir` outside long-held cache lock if implementation supports it.
- Provide two population paths:
  - `read_dir_listing(&self, dir)`: direct cache lookup/miss path used by `list_files`.
  - `store_listing_snapshot(&self, dir, entries)`: walker warm-up path used by `WorkspaceWalker` after ignore-filtered traversal discovers entries under a directory.
- On file metadata errors for individual entries, preserve current `list_files` behavior where `file_type`/entry errors fail list operation. For walker consumers, cache can be ignored on errors.

Why: Repeated direct directory scans (`list_files`, optional grep directory pre-read) can reuse stable metadata while avoiding stale content risks.

Acceptance criteria:

- Cache hit returns listing without another `read_dir` when path mtime unchanged and TTL valid.
- Directory mtime change yields miss and refreshed listing.
- TTL expiry yields miss and refreshed listing even if mtime unchanged.
- Cache stores no file content fields.
- Walker can warm cache through `store_listing_snapshot`, and later `list_files` for same directory can hit cached listing when mtime/TTL still match.
- Lock poisoning maps to clear `anyhow` error if encountered.

Guardrails:

- Do not persist cache to disk.
- Do not cache `read` file contents.
- Do not cache authorization decisions; callers still resolve/check path first.
- Do not silently ignore `read_dir` errors in `list_files`, preserving current user-visible failure behavior.

Verification:

- Unit test: repeated `read_dir_listing(path)` returns second `cache_hit = true`.
- Unit test: adding/removing file changes dir mtime/key and returns miss plus new entry list.
- Unit test: tiny TTL expires and returns miss after sleep.
- Unit test: `DirectoryListingEntry` has metadata fields only; no content string/bytes storage.

### Phase 3 — Thread shared services through runtime

#### 4. Add shared fields to `ToolRuntime`

What: Store shared walker/cache on runtime and preserve them across clones.

Where: `src/tools/runtime.rs`

Details:

- Import `tools::{..., workspace, fs_cache}`.
- Add fields:
  - `pub(super) workspace_walker: Arc<workspace::WorkspaceWalker>`
  - `pub(super) fs_cache: Arc<fs_cache::FsCache>`
- Initialize in `new_with_settings`:
  - `workspace_walker: Arc::new(workspace::WorkspaceWalker::default())`
  - `fs_cache: Arc::new(fs_cache::FsCache::default())`
- Clone in `clone_for_cwd_with_subagent_depth` with `Arc::clone`.
- Update `Debug` to include minimal safe cache stats if implemented (`fs_cache_entries`) or omit internals via `finish_non_exhaustive`.
- Keep `path_search` field until find refactor proves removable; delete it only if no references remain and tests pass.

Why: Built-in tools run through cloned runtimes; shared `Arc` preserves one cache/walker service per parent runtime and subagent clone chain.

Acceptance criteria:

- Runtime clones share same `fs_cache` and `workspace_walker` arcs.
- `WorkspaceWalker` has access to same `FsCache` instance either by holding `Arc<FsCache>` or receiving `&FsCache` from each `walk(...)` call; avoid constructing a separate cache inside walker.
- Existing tests constructing `ToolRuntime::new(...)` compile.
- `ToolRuntime` remains `Clone` and blocking/synchronous.

Guardrails:

- Do not use `Rc` or non-thread-safe interior state.
- Do not add global singleton caches outside runtime.
- Do not change `cwd` / `cwd_canonical` clone behavior.

Verification:

- Add runtime unit test near disabled-tool tests: cloned runtime sees same `Arc::ptr_eq(&runtime.fs_cache, &cloned.fs_cache)` and same for walker.
- `cargo check`.

### Phase 4 — Route consumers

#### 5. Route `find` through `WorkspaceWalker`

What: Replace local `WalkBuilder` in find path search with shared walker call.

Where: `src/tools/find.rs`

Details:

- Remove direct `use ignore::WalkBuilder`.
- Change `FindSearchService::path_search(...)` to accept `&workspace::WorkspaceWalker` or include walker in `FindPathSearchRequest` as a reference. Preferred:
  - `path_search(&self, walker: &workspace::WorkspaceWalker, request: FindPathSearchRequest)`
  - `ToolRuntime::find` calls `self.path_search.path_search(&self.workspace_walker, request)`.
- Change `collect_path_matches(...)` to accept walker/cache and call options:
  - `include_files: true`
  - `include_dirs: true`
  - `skip_dirs: &[".git", "target"]`
  - cancellation: `None`
- Ensure walker call warms `FsCache` for visited directories; `find` does not need to read from cache directly.
- Preserve output relative path logic, fuzzy scoring, kind filtering, offset/limit, and metadata exactly.

Why: `find` becomes primary recursive consumer of shared walker while preserving fuzzy search behavior.

Acceptance criteria:

- Existing find tests pass unchanged.
- Find still supports files/directories/mixed and scoped path prefix behavior.
- Gitignored entries remain excluded.
- Absolute outside-cwd behavior when enabled still returns absolute matches.

Guardrails:

- Do not change `FindPathMatch` output formatting.
- Do not add cancellation to public find path unless dispatch already passes it; keep scope minimal.
- Remove unused imports and dead helper code after conversion.

Verification:

```bash
cargo test --quiet tools::find
```

#### 6. Route fallback `grep` through `WorkspaceWalker` and optional listing cache

What: Replace `walkdir::WalkDir` fallback traversal with shared walker; use cache for direct directory listing metadata where useful without changing grep content read semantics.

Where: `src/tools/grep.rs`

Details:

- Remove `use walkdir::WalkDir` from `grep.rs` and remove direct dependency use in this file.
- For `path.is_file()`, keep direct `process_grep_fallback_file` behavior.
- For directory path:
  - Call `self.workspace_walker.walk(...)` with shared `self.fs_cache`, `include_files: true`, `include_dirs: false`, `skip_dirs: &[".git", "target"]`, `cancel_interval: 32`, `cancellation: Some(cancellation)`.
  - Iterate returned file entries in traversal order and call `process_grep_fallback_file` exactly as today.
- Do not cache grep file contents. Cache consumption for grep is via shared walker warm-up of visited directory listings; subsequent directory listing consumers can reuse those snapshots while grep search correctness still reads fresh file bytes.
- Preserve truncation/time/bytes/files metadata and context output lines.

Why: Fallback grep becomes gitignore-aware through same walker and removes `walkdir` duplication; file content reading remains uncached for correctness.

Acceptance criteria:

- Fallback grep directory scans use `WorkspaceWalker`.
- Fallback grep consumes shared cache through walker listing warm-up and never caches file contents.
- Fallback grep respects `.gitignore`, `.git`, and `target` skips.
- `matches_returned`, `files_scanned`, `bytes_scanned`, `truncated`, `timed_out`, and `limit_reason` semantics remain stable.
- Cancellation still checked during traversal and file reading.
- No file contents cached.

Guardrails:

- Do not change primary `rg` path; walker integration applies only when `rg` spawn is unavailable.
- Do not add regex prefiltering in walker.
- Do not count directories as files scanned.
- Do not hide file read errors differently than current fallback.

Verification:

- Add focused fallback test using fake missing `rg_bin` path or direct `grep_fallback_with_limits`: gitignored matching file is not returned.
- Existing grep tests pass.
- `cargo test --quiet tools::grep`.

#### 7. Route `repo_map` through `WorkspaceWalker`

What: Replace repo_map-local `WalkBuilder` with shared walker while keeping source file filters and cancellation cadence.

Where: `src/tools/repo_map.rs`

Details:

- Remove direct `use ignore::WalkBuilder`.
- Change `collect_files(...)` signature to accept `&workspace::WorkspaceWalker`.
- `ToolRuntime::repo_map` passes `&self.workspace_walker`.
- Directory options:
  - `include_files: true`
  - `include_dirs: false`
  - `skip_dirs: &[".git", "target", "node_modules", ".venv", "dist", "build"]`
  - `cancel_interval: WALK_CANCEL_INTERVAL`
  - `cancellation: Some(cancellation)`
  - shared `self.fs_cache` passed/owned so visited dirs warm cache
- Keep explicit file path behavior unchanged: validate supported extension, metadata byte cap, and no directory walk.
- Keep `REPO_MAP_MAX_FILES`, `REPO_MAP_MAX_FILE_BYTES`, language filters, ranking, rendering, and metadata unchanged.

Why: repo_map gets same gitignore/AGENTS discovery path and retains its existing bounds/cancellation behavior.

Acceptance criteria:

- Existing repo_map output order remains deterministic enough for current tests.
- Gitignored source files are skipped.
- Vendor/build dirs remain skipped.
- Cancellation still checked during walking and parse phases.
- `files_scanned` / `files_parsed` counters preserve current meaning.

Guardrails:

- Do not include `AGENTS.md` in source parse set unless language extension matches; discovery list is separate.
- Do not change tree-sitter languages or ranking.
- Do not widen max file/file-count caps.

Verification:

```bash
cargo test --quiet repo_map
```

#### 8. Route `list_files` through `FsCache`

What: Replace direct `std::fs::read_dir()` loop with shared cache directory listing.

Where: `src/tools/list_files.rs`

Details:

- Keep `resolve_existing_path` and `path.is_dir()` checks exactly.
- `read` acceptance note: in this repository the directory-listing tool is `list_files`; `read` (`src/tools/fs.rs`) reads file contents only and must not consume `FsCache` because cache is listings-only. This implements issue's "read consumes cache for directory listings" requirement at the actual directory-listing surface: `list_files`.
- Call `self.fs_cache.read_dir_listing(&path)?`.
- Filter cached entries by `file_type.is_file()` or `include_directories && file_type.is_dir()`.
- Preserve `MAX_FILES` truncation behavior before sorting? Current code truncates after filesystem iteration then sorts selected names. For output compatibility, keep effective behavior by iterating cached listing in read_dir order if stored raw; then sort after selection.
- Preserve file/directory counts based only on returned non-truncated entries, matching current behavior.
- Metadata output unchanged. Do not expose cache hit/miss to provider metadata unless tests require; hidden cache stats avoid output format drift.

Why: `list_files` is issue's directory-listing read consumer and safest cache integration point.

Acceptance criteria:

- Existing list_files tests pass unchanged.
- Repeated calls share cached directory listing until mtime or TTL invalidates.
- Output content remains newline-joined sorted names.
- Metadata fields remain `path`, `files`, `directories`, `truncated` only.

Guardrails:

- Do not cache file content for `read` file tool.
- Do not expose cache internals in provider-visible output.
- Do not skip authorization or canonicalization on cache hit.

Verification:

```bash
cargo test --quiet list_files
```

### Phase 5 — Tests and cleanup

#### 9. Add focused tests for walker/cache acceptance criteria

What: Cover issue-specific behavior at module and consumer seams.

Where:

- `src/tools/workspace.rs` unit tests.
- `src/tools/fs_cache.rs` unit tests.
- Existing consumer tests in `src/tools/find.rs`, `src/tools/grep.rs`, `src/tools/repo_map.rs`, `src/tools/list_files.rs` when seam-specific.

Test cases:

- Walker gitignore filtering:
  - Create temp repo-like dir with `.gitignore` ignoring `ignored.txt`.
  - Walk root with files included.
  - Assert `ignored.txt` absent and visible file present.
- Walker AGENTS.md discovery:
  - Create `AGENTS.md` at root and nested path.
  - Walk once.
  - Assert both in `agents_files`.
- Cache hit/miss:
  - First `read_dir_listing` miss; second hit with no changes.
- mtime invalidation:
  - Add or remove file, force mtime change if platform needs small sleep/touch; next listing miss and contains new state.
- TTL expiry:
  - Construct `FsCache::with_ttl(Duration::from_millis(1))`, sleep beyond TTL, assert miss.
- Consumer compatibility:
  - `find` still excludes `.gitignore` ignored file and warms cache for walked root.
  - fallback `grep` excludes `.gitignore` ignored file, keeps metadata, and warms cache for walked dirs.
  - `repo_map` excludes gitignored supported source file and warms cache for walked dirs.
  - `list_files` repeated call returns same content and metadata.
- Shared cache proof:
  - Run walker through `find` or `grep_fallback_with_limits`, then call `self.fs_cache.read_dir_listing(root)` or `list_files` and assert cache hit through test-only stats/helper without exposing hit metadata to providers.

Why: Tests prove shared layer behavior and guard output compatibility.

Acceptance criteria:

- Tests fail if walker stops respecting gitignore.
- Tests fail if AGENTS.md discovery disappears.
- Tests fail if cache ignores mtime or TTL.
- Tests fail if target tool output shape changes unexpectedly.
- Tests fail if recursive walker consumers stop warming shared `FsCache`.

Guardrails:

- Keep tests tempdir-only and credential-free.
- Avoid sleeps longer than needed; prefer explicit directory mtime manipulation if available, but simple small sleep acceptable for TTL test only.
- Do not add broad snapshot tests for provider output.

Verification:

```bash
cargo test --quiet workspace
cargo test --quiet fs_cache
cargo test --quiet tools::find
cargo test --quiet tools::grep
cargo test --quiet repo_map
cargo test --quiet list_files
```

#### 10. Remove dead imports/dependencies usage and verify full suite

What: Clean up duplicate walkers and dead code introduced by refactor.

Where:

- `src/tools/find.rs`: remove `ignore::WalkBuilder` import.
- `src/tools/grep.rs`: remove `walkdir::WalkDir` import.
- `src/tools/repo_map.rs`: remove `ignore::WalkBuilder` import.
- `src/tools/runtime.rs`: remove `path_search` only if no longer needed; otherwise keep since current service abstraction remains useful.
- `Cargo.toml`: do not remove `walkdir` dependency unless no other source uses it and `cargo machete`/search proves unused; issue only targets tool walk sites.

Why: Dead imports and unused dependency paths obscure shared-walker adoption.

Acceptance criteria:

- No unused imports or dead helper functions from old walkers remain in target files.
- `grep.rs` no longer uses `walkdir` directly.
- `find.rs` and `repo_map.rs` no longer build `WalkBuilder` directly.
- `cargo clippy -- -D warnings` passes.

Guardrails:

- Do not remove `walkdir` from `Cargo.toml` unless repo-wide search confirms no remaining references.
- Do not alter unrelated tools or settings.

Verification:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

## File-by-File Change Map

| File | Change | Why |
| --- | --- | --- |
| `src/tools/mod.rs` | Add `workspace` and `fs_cache` modules | Shared layer lives under tools subsystem |
| `src/tools/workspace.rs` | New walker API, options/result structs, cache warm-up, tests | Single gitignore-aware recursive traversal + AGENTS.md discovery + shared listing-cache population |
| `src/tools/fs_cache.rs` | New cache API, listing structs, tests | TTL + mtime directory listing cache, no content cache |
| `src/tools/runtime.rs` | Add `Arc` fields, initialize/share through clone, test sharing | Shared state available to all target tools and subagent runtime clones |
| `src/tools/find.rs` | Replace local `WalkBuilder` use with `WorkspaceWalker` | Shared walker consumer; preserve fuzzy find behavior |
| `src/tools/grep.rs` | Replace fallback `WalkDir` traversal with `WorkspaceWalker`; keep `rg` path untouched | Shared walker consumer for Rust fallback |
| `src/tools/repo_map.rs` | Replace local `WalkBuilder` with `WorkspaceWalker` | Shared walker consumer with preserved cancellation/caps |
| `src/tools/list_files.rs` | Use `FsCache` listing | Directory listing read consumer uses cache |
| `Cargo.toml` / `Cargo.lock` | Usually no change | Dependencies already available; remove `walkdir` only if proven repo-wide unused |

## Risks / Unknowns

- Directory mtime granularity differs by filesystem. Tests may need small sleep or explicit `filetime` if already available; do not add dependency unless tests are flaky without it.
- `ignore::WalkBuilder.standard_filters(true)` and old `walkdir` fallback grep differ: fallback grep may newly respect `.gitignore`. This is required by issue but may reduce grep fallback matches versus old behavior.
- AGENTS.md discovery is surfaced but unused. Future integration with instruction discovery must be separate work to avoid changing prompt context semantics here.
- Cache acceptance says grep consumes cache, but grep must read contents fresh. Plan satisfies this by making walker consumers warm shared directory listing cache while keeping file content uncached; do not fake cache hits in grep metadata.

## Verification Expectations

Implementation should finish with:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

Focused checks before full suite:

```bash
cargo test --quiet workspace
cargo test --quiet fs_cache
cargo test --quiet tools::find
cargo test --quiet tools::grep
cargo test --quiet repo_map
cargo test --quiet list_files
```

## Ready Criteria

- Single shared walker exists and all recursive target tool paths consume it.
- Shared walker warms `FsCache` for visited directories; tests prove cross-consumer cache reuse.
- Directory listing cache exists and `list_files` consumes it without output changes.
- Fallback grep no longer uses `walkdir` directly.
- `find` / `repo_map` no longer build `WalkBuilder` directly.
- Tests cover gitignore filtering, AGENTS.md discovery, cache hit/miss, mtime invalidation, and TTL expiry.
- Runtime remains blocking/synchronous and cwd/root safety remains caller-owned.
