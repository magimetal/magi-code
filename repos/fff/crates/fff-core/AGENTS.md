<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF CORE KNOWLEDGE BASE

## OVERVIEW
`fff-search` is the resident search engine. It owns the indexed file set, filesystem watcher, fuzzy path search, live grep, git status, frecency, query history, and content prefilters.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Picker lifecycle, scan, watcher, search entry points | `src/file_picker.rs`, `src/scan.rs`, `src/background_watcher.rs` |
| Fuzzy scores and result/path data | `src/score.rs`, `src/types.rs`, `src/file_picker.rs` |
| Plain, regex, fuzzy, and multi-pattern grep | `src/grep.rs` |
| Content prefilter and mmap/cache overlays | `src/bigram_filter.rs`, `src/bigram_query.rs`, `src/types.rs` |
| Frecency and query history LMDB stores | `src/dbs/`, especially `frecency.rs` and `query_tracker.rs` |
| Git repository detection and status cache | `src/git.rs` |
| Thread-safe handles and scan/rescan waits | `src/shared.rs` |
| Public exports and feature flags | `src/lib.rs`, `Cargo.toml` |

## CONVENTIONS
- `FilePicker` is not `Sync`. Cross-thread users go through `SharedFilePicker`, `SharedFrecency`, and `SharedQueryTracker`.
- Walks, watcher work, mmap/content-index warmup, git status, and frecency updates run outside picker write locks; the guarded post-scan snapshot is the approved off-lock indexing exception.
- Search consumes `fff-query-parser` results; choose the frontend parser config instead of reparsing query strings here.
- Path arenas, `StableVec` storage, tombstones, and post-scan snapshot lifetimes must remain valid together; `FileItem` paths are arena-backed.
- Defaults are narrow: no symlink following or filesystem-root/home scanning unless the caller opts in. `zlob` requires the pinned Zig toolchain.

## ANTI-PATTERNS
- Do not use one `FilePicker` from multiple threads or hold a write lock across filesystem/search work.
- Do not drop or replace arena-backed storage while readers or post-scan snapshots can resolve paths.
- Do not change watcher/root/symlink defaults, pagination, score components, or result ownership without every frontend.
- Do not duplicate query-constraint detection in Lua, JS, C, or MCP code.

## COMMANDS
```bash
make test-rust
cargo test -p fff-search --features zlob
make test-stress
```
