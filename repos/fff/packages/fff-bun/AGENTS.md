<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF BUN SDK KNOWLEDGE BASE

## OVERVIEW
`@ff-labs/fff-bun` implements the public `FileFinderApi` through `bun:ffi`. It supports normal Bun runs and `bun --compile` standalone binaries while preserving the native result/ownership contract.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Public lifecycle/search API | `src/finder.ts` |
| Bun FFI definitions, layouts, decoding, and frees | `src/ffi.ts` |
| Public types and shared instance surface | `src/fff-api.ts` |
| Downloaded/platform binary resolution | `src/download.ts`, `src/platform.ts` |
| Embedded compiled-binary imports | `src/embedded.ts` |
| Examples and lifecycle/FFI tests | `examples/`, `test/` |

## CONVENTIONS
- Keep Bun method names, `Result<T>` behavior, result fields, pagination, and defaults aligned with the public Node contract; preserve public Bun API stability.
- `ffiDefinition` must match the C header. Manual `FffResult`/`FffCreateOptions` offsets, bool alignment, pointer reads, and grep mode numbers are ABI code.
- Release every native envelope, payload, string, and scan-progress pointer through its corresponding `fff_*` function; `NativeHandle` is invalid after `destroy()`.
- `embedded.ts` uses statically analyzable `type: "file"` imports so `bun --compile` bundles the library. Linux compiled builds require `FFF_LIBC` (`gnu` or `musl`).

## ANTI-PATTERNS
- Do not edit the generated API copy here; keep the public shape aligned through the shared-package workflow.
- Do not replace Rust frees with Bun memory management, decode nullable pointers without checks, or read the wrong 64-bit layout.
- Do not remove static embedding imports or assume runtime package lookup works inside `$bunfs`.
- Do not add client-side sorting that changes native frecency order.

## COMMANDS
```bash
make prepare-bun
make test-bun
make test-bun-compile
cd packages/fff-bun && bun run typecheck
```
