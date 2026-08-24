<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../../AGENTS_CUSTOM.MD`-->
# vendor/libghostty-vt/src/terminal/c KNOWLEDGE BASE

## OVERVIEW
Zig adapters for the terminal implementation's public C ABI. Layout, symbols, ownership, and header agreement matter more than minimal wrappers.

## WHERE TO LOOK
| Layer | Location | Notes |
|------|----------|-------|
| C-facing implementation | `src/terminal/c/<module>.zig` | Define each API area and its ABI types. |
| Re-exports | `src/terminal/c/main.zig` | Keep the C module surface complete. |
| Library exports | `src/lib_vt.zig` | Export matching `ghostty_` symbols. |
| Public declarations | `include/ghostty/vt/` | Match function, type, enum, and ownership contracts. |
| ABI helpers | `src/lib/enum.zig`, `struct.zig`, `union.zig`, `allocator.zig` | Use checked conversion/layout helpers. |

## ADDING OR CHANGING AN API
Propagate every C-facing function through all four layers:
1. Define it in `src/terminal/c/<module>.zig`.
2. Re-export it from `src/terminal/c/main.zig`.
3. Add its `@export` with the `ghostty_` symbol name in `src/lib_vt.zig`.
4. Declare it in the matching header under `include/ghostty/vt/`.

Keep `include/ghostty/vt.h` ordered as macros, forward declarations, types, then functions.

## ABI RULES
- Prefer opaque pointers for long-lived objects.
- Use `extern` structs; sized structs put `size: usize = @sizeOf(Self)` first and callers use `GHOSTTY_INIT_SIZED`.
- Convert tagged unions with `lib.TaggedUnion`; preserve padding and size checks.
- C enum order is stable ABI; use holes for removals and required max-value sentinels.
- Every exported C wrapper function uses `callconv(lib.calling_conv)`.
- Preserve the exact matching-header return type: use Zig `Result`/C `GhosttyResult` only when that declared fallible contract requires it; keep `void`, `bool`, and pointer returns as declared.
- Keep allocation/free sides and lengths explicit.

## VERIFICATION
Header/enum agreement is checked by `checkGhosttyHEnum` and header translation tests. Run focused `test-lib-vt` checks after ABI changes.

## ANTI-PATTERNS (THIS PROJECT)
- Do not change only one ABI layer or paper over layout failures with casts.
- Do not open upstream issue/PR content from the vendored snapshot or create insulting files.
