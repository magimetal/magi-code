<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF NODE SDK KNOWLEDGE BASE

## OVERVIEW
`@ff-labs/fff-node` wraps `fff-c` with a typed `FileFinder` API for Node 18+. It provides independent native instances, explicit `Result` values, search/grep methods, scan controls, and platform binary resolution.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Public lifecycle/search API | `src/finder.ts` |
| ffi-rs loading, calls, C layouts, parsing, and frees | `src/ffi.ts` |
| Public types and shared instance surface | `src/fff-api.ts` |
| Native library lookup and download | `src/binary.ts`, `src/postinstall.ts` |
| OS/arch/libc package naming | `src/platform.ts` |
| End-to-end and stress coverage | `test/`, root `Makefile` |

## CONVENTIONS
- Keep the public Node method names, result fields, pagination, defaults, and `Result<T>` behavior stable with the Bun contract.
- `FileFinder.create()` owns one opaque native handle. Call `destroy()` exactly once; methods guard use-after-destroy and return the shared result shape.
- Read `FffResult*` as raw external pointers, decode with `restorePointer`, and free through `fff_free_result`; check nullable pointers explicitly.
- Keep `FffCreateOptions`, result/accessor layouts, snake-to-camel conversion, grep modes, and native free functions aligned with `crates/fff-c/include/fff.h`.
- Optional platform packages and the documented source-build path are both valid inputs to `findBinary()`.

## ANTI-PATTERNS
- Do not edit the generated API copy here or put package-private FFI layouts in the public contract.
- Do not use libc/JavaScript garbage collection instead of Rust free functions or inspect the opaque native handle.
- Do not forget envelopes, nested payloads, strings, or scan-progress frees.
- Do not client-sort results or silently alter the typed result shape.

## COMMANDS
```bash
make prepare-node
make test-node
make test-node-stress
cd packages/fff-node && npm run typecheck
```
