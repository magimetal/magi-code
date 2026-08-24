<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF NEOVIM RUST BRIDGE KNOWLEDGE BASE

## OVERVIEW
`fff-nvim` is the `mlua`/LuaJIT `cdylib` used by the Neovim plugin. It owns shared picker, frecency, and query-tracker handles, then converts core results into Lua tables.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Lua exports, shared globals, init/reindex/search lifecycle | `src/lib.rs` |
| Core result to Lua table conversion | `src/lua_types.rs` |
| Lua-facing error conversion | `src/error.rs` |
| Tracing and native diagnostics | `src/log.rs`, `src/hex_dump.rs` |
| Path shortening exposed to UI | `src/path_shortening.rs` |
| Native benchmarks/profiling | `benches/`, `src/bin/` |
| Lua loader/platform library resolution | `../../lua/fff/rust/init.lua` | Native library lookup from the Neovim side. |

## CONVENTIONS
- `FILE_PICKER`, `FRECENCY`, and `QUERY_TRACKER` are lazy shared handles; route concurrent access through core wrappers, not raw globals or pickers.
- Initialization, rescan, and directory changes return quickly to Neovim. Filesystem walks, reindexing, and long waits stay on worker threads; Lua polls bounded readiness helpers.
- Keep Lua result keys, scores, locations, grep metadata, pagination, and mixed-item `type` values aligned with callers.
- Preserve explicit `PickerInitOpts` scope flags; core does not widen symlink/root/home access implicitly.
- Use `LuaResult`/`IntoLuaResult` for failures and keep library loading in the loader's tested search/download paths.

## ANTI-PATTERNS
- Do not block the Neovim main loop on scans, database work, or picker locks.
- Do not expose a Rust function without matching Lua call sites and result-shape coverage.
- Do not bypass `SharedFilePicker` or invalidate shared state while a worker can still finish against it.
- Do not change allocator, entry point, or artifact naming without checking loader and release builds.

## COMMANDS
```bash
make build
make test-lua
make test-lua-snap
cargo test -p fff-nvim --lib
```
