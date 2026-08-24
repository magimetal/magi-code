<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../../../../AGENTS_CUSTOM.MD

# vendor/libghostty-vt/include/ghostty/vt KNOWLEDGE BASE

## OVERVIEW
Public C headers for the libghostty-vt ABI: terminal state, grids, input, rendering, colors, styles, graphics, and platform/system types.

## STRUCTURE
- Core: `terminal.h`, `screen.h`, `grid_ref.h`, `grid_ref_tracked.h`, `types.h`.
- Input/device: `key.h`, `mouse.h`, `focus.h`, `paste.h`, `device.h`, `modes.h`.
- Rendering/data: `render.h`, `formatter.h`, `color.h`, `style.h`, `sgr.h`, `point.h`.
- Protocol/features: `osc.h`, `kitty_graphics.h`, `selection.h`, `size_report.h`, `wasm.h`.
- Support: `allocator.h`, `build_info.h`, `sys.h`; `include/ghostty/vt.h` is the umbrella header.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add or change an API | matching `src/terminal/c/` module | Update wrapper, export, and header together. |
| Change a public type | matching header and `src/lib/` helper | Check size, alignment, ownership, and init macros. |
| Change an enum | header plus Zig enum helper | Preserve ABI order, holes, and final max sentinel. |
| Change umbrella exposure | `include/ghostty/vt.h` | Keep include order and public surface intentional. |

## CONVENTIONS
- Keep declarations C-compatible and ordered consistently within the umbrella header.
- All public C enums end with the required max-value sentinel for portable integer sizing.
- Sized structs expose their size contract; opaque handles remain opaque and allocator ownership stays explicit.
- Treat headers as generated/public ABI inputs, not a place to paper over Zig layout errors.

## ANTI-PATTERNS (THIS PROJECT)
- Do not edit a header without checking its Zig wrapper, export symbol, and ABI tests.
- Do not reorder enum values or change struct padding casually.
- Do not add undocumented ownership or nullability assumptions to a public declaration.
- Do not introduce insulting files or upstream issue/PR content from the vendored snapshot.

## NOTES
Run the focused `test-lib-vt` checks after ABI changes; Herdr's vendor patch/provenance index still governs source updates.
