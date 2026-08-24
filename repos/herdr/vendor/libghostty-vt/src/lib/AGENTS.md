<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../../../AGENTS_CUSTOM.MD

# vendor/libghostty-vt/src/lib KNOWLEDGE BASE

## OVERVIEW
Shared Zig helpers for C-compatible enums, structs, tagged unions, allocation, strings, target traits, and public library types.

## STRUCTURE
- `enum.zig`: C enum conversion, holes, and sentinel checks.
- `struct.zig`: sized/extern struct layout and initialization helpers.
- `union.zig`: tagged-union conversion, padding, and size validation.
- `allocator.zig`, `string.zig`: allocation and string ownership helpers.
- `target.zig`, `types.zig`, `main.zig`: target traits, shared types, and exports.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change a C enum | `enum.zig`, matching `src/terminal/c/`, headers | Preserve order, holes, and final max sentinel. |
| Change a C struct | `struct.zig`, matching ABI type | Keep size field, alignment, padding, and init contract. |
| Change allocation | `allocator.zig`, `string.zig` | Match allocation/free side and explicit lengths. |
| Change shared export | `main.zig`, `types.zig` | Check every library and wrapper consumer. |

## CONVENTIONS
- These helpers encode ABI invariants; prefer extending a checked helper over open-coded layout logic.
- Keep compile-time validation close to the type it protects.
- Treat public C layout and ownership as unstable API changes that still require complete propagation.

## ANTI-PATTERNS (THIS PROJECT)
- Do not cast around a failed size, alignment, enum, union, or allocator check.
- Do not add a public type here without checking its C wrapper, export, and header.
- Do not free memory through a different allocator or hide length/ownership in a sentinel convention.
