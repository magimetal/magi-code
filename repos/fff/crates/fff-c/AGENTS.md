<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF C ABI KNOWLEDGE BASE

## OVERVIEW
`fff-c` is the `cdylib` C boundary over `fff-search`. It exposes opaque instances, search/grep operations, C-compatible result structs, accessors, and explicit free functions for C, Node, and Bun callers.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Exported lifecycle and search functions | `src/lib.rs` |
| `repr(C)` options, result envelopes, and payload layouts | `src/ffi_types.rs` |
| String/result accessors and null-safe tests | `src/accessors.rs` |
| Generated public C declarations | `include/fff.h` |
| External C smoke coverage | `tests/smoke.c` |
| Header generation settings | `cbindgen.toml`, root `Makefile` |

## CONVENTIONS
- Each instance is an opaque `FffInstance`; create with versioned `FffCreateOptions` and release with `fff_destroy`.
- `FffResult` envelopes use `fff_free_result`; payloads use matching frees such as `fff_free_search_result`, `fff_free_grep_result`, and `fff_free_string`. Never use libc `free()`.
- Keep options versioning, `#[repr(C)]` field order, pointer widths, bool alignment, and grep modes (`0` plain, `1` regex, `2` fuzzy) synchronized with every reader.
- Null/empty optional strings mean unset; new options append to the versioned struct. Accessors preserve null behavior and parent ownership.

## ANTI-PATTERNS
- Do not edit `include/fff.h` by hand; regenerate it with `make header`.
- Do not change exported names, layouts, ownership, numeric modes, or free functions without C smoke and Node/Bun FFI coverage.
- Do not return borrowed Rust data across the ABI or free an instance/result twice.

## COMMANDS
```bash
make build-c-lib
make header
make test-c-smoke
make test-c-api
```
