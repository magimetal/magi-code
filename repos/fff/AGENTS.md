<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../AGENTS_CUSTOM.MD

# PROJECT KNOWLEDGE BASE

## OVERVIEW
FFF is a Rust 2024 workspace for resident, typo-tolerant file and content search.
The `fff-search` engine feeds C, Neovim, MCP, Node, Bun, and Pi frontends through thin integration boundaries.

## STRUCTURE
```text
fff/
├── crates/                 # Rust engine and integration frontends
│   ├── fff-core/           # package fff-search: index, watcher, search, databases
│   ├── fff-grep/           # standalone byte-slice line matcher/searcher
│   ├── fff-query-parser/   # shared query/constraint/location parser
│   ├── fff-c/              # C ABI cdylib with generated header
│   ├── fff-nvim/           # mlua Neovim shared library
│   └── fff-mcp/            # MCP stdio server
├── lua/fff/                # Neovim API, state, picker, preview, and UI
├── packages/               # Node, Bun, Pi, shared contract, platform binaries
├── tests/                  # Lua e2e/snapshots and supporting fixtures
├── scripts/                # diagnostics, benchmarks, and release helpers
├── Makefile                # build/test/lint/format/release targets
└── .github/workflows/      # Rust, Lua, JS, C, Nix, and release CI
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Indexing, watcher, fuzzy paths | `crates/fff-core/src/` | `FilePicker` owns index lifecycle and shared handles. |
| Grep and content indexing | `crates/fff-core/src/grep.rs`, `bigram_*` | Plain, regex, fuzzy, and multi-pattern paths. |
| Query syntax | `crates/fff-query-parser/src/` | Frontend configs choose constraint behavior. |
| C ABI | `crates/fff-c/src/`, `crates/fff-c/include/fff.h` | Layouts, accessors, ownership, and frees. |
| Neovim bridge and UI | `crates/fff-nvim/`, `lua/fff/` | Rust engine boundary; Lua lifecycle, input, and rendering. |
| MCP behavior | `crates/fff-mcp/src/` | Agent guidance, cursors, fallbacks, and output budgets. |
| SDKs and public shapes | `packages/fff-node/`, `packages/fff-bun/`, `packages/pi-fff/`, `packages/shared/` | Typed frontend contracts and platform loading. |
| Tests/release | `tests/`, `Makefile`, `.github/workflows/` | Use the matching target when one exists. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `FilePicker` | struct | `crates/fff-core/src/file_picker.rs` | Index, watcher, fuzzy path search, grep entry point. |
| `SharedFilePicker` | struct | `crates/fff-core/src/shared.rs` | Concurrent handle for the non-`Sync` picker. |
| `FffInstance` | struct | `crates/fff-c/src/lib.rs` | Opaque per-instance C state. |
| `FffServer` | struct | `crates/fff-mcp/src/server.rs` | MCP tool router and cursor store. |
| `FileFinderApi` | interface | `packages/shared/fff-api.ts` | Shared Node/Bun instance surface. |
| `fffExtension` | function | `packages/pi-fff/src/index.ts` | Pi tools, modes, mentions, and output policy. |

## CONVENTIONS
- Prefer `make` targets when a matching target exists; otherwise use focused Cargo, Bun, Node, or Neovim commands.
- Performance-critical indexing, search, watcher, and FFI work stays in Rust; Neovim-specific validation, input, and rendering stay in Lua.
- Prefer struct methods over free functions; split a file when it contains more than two impl blocks.
- Scrutinize locks: never hold a write lock across filesystem/search work, database work, or long watcher operations.
- Public Lua functions use `vim.validate` and typed docs; update README for public config, highlights, shortcuts, and behavior changes.
- Do not introduce breaking changes to top-level Rust/Lua/C/Bun APIs; update adapters and tests together.
- Keep query constraint detection in `fff-query-parser`; frontends consume its structured result.

## ANTI-PATTERNS (THIS PROJECT)
- Do not hand-edit `crates/fff-c/include/fff.h`; regenerate it with `make header`.
- Do not change `repr(C)` layouts, field order, pointer ownership, numeric modes, result accessors, or free functions without all FFI readers/tests.
- Do not use `FilePicker` directly across threads or bypass `SharedFilePicker` and the guarded post-scan snapshot path.
- Do not widen root/home/symlink scanning defaults or silently remove result/instance free functions.
- Do not make MCP agents search whole expressions or regex when a literal identifier or `multi_grep` is sufficient; follow `MCP_INSTRUCTIONS`.
- Do not break picker navigation, selection, or preview when changing UI; test both top and bottom prompt positions.

## COMMANDS
```bash
make build
make test
make test-rust
make test-lua-snap
make lint
make check  # source-mutating formatters
```

## NOTES
- Release CI builds Neovim, C, and MCP artifacts across Linux glibc/musl, macOS, Windows, and Android, then publishes platform packages.
- Keep `CLAUDE.md -> AGENTS.md` intact; it is the only opposite-name symlink in this hierarchy.
