<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF SHARED API KNOWLEDGE BASE

## OVERVIEW
`packages/shared/fff-api.ts` is the canonical, self-contained public TypeScript contract for the Node and Bun `FileFinder` implementations.
Only cross-package types, helpers, and the `FileFinderApi` instance surface belong here.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Result helpers and initialization | `fff-api.ts` | `Result<T>`, `ok`, `err`, and `InitOptions`. |
| File, directory, mixed, and score shapes | `fff-api.ts` | Preserve field names, discriminants, and pagination types. |
| Grep and multi-grep contract | `fff-api.ts` | Modes, opaque cursors, context, budgets, and definition flags. |
| Shared instance methods | `fff-api.ts` (`FileFinderApi`) | Node and Bun must implement this surface identically. |
| Copy/check mechanism | `../../Makefile` | `sync-js-api` copies this file to both package-local generated files. |

## CONVENTIONS
- Keep this file self-contained: no imports from package-local modules; each SDK compiles its own verbatim copy.
- Public methods return the shared `Result<T>` union, use camelCase fields, and preserve file/directory/mixed discriminants.
- Cursors are opaque branded values; callers pass `nextCursor` back rather than constructing offsets.
- Defaults and option meanings must match the Rust/C API, including scan readiness, grep modes, budgets, and result ownership expectations.
- The copied Node/Bun files are generated outputs. Edit this source, then run `make sync-js-api`; use `make sync-js-api-check` to verify drift.

## ANTI-PATTERNS
- Do not put FFI layouts, binary loading, platform detection, or package-specific static helpers in the shared contract.
- Do not hand-edit `packages/fff-node/src/fff-api.ts` or `packages/fff-bun/src/fff-api.ts`.
- Do not rename public fields, change discriminant strings, or alter cursor/result semantics without updating both SDKs and their tests.
- Do not add an import that makes one package's copy fail to compile.

## COMMANDS
```bash
make sync-js-api
make sync-js-api-check
```
