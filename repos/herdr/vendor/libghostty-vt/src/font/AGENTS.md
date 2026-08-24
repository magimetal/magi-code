<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../../../AGENTS_CUSTOM.MD

# vendor/libghostty-vt/src/font KNOWLEDGE BASE

## OVERVIEW
Ghostty font discovery, face loading, shaping, glyph metrics, shared grids, sprites, and embedded font resources.

## STRUCTURE
- `main.zig`, `library.zig`, `backend.zig`: font library and platform backend boundary.
- `face.zig`, `Collection.zig`, `DeferredFace.zig`: face and collection lifetime/selection.
- `shape.zig`, `Metrics.zig`, `Glyph.zig`: shaping, metrics, and glyph results.
- `Atlas.zig`, `SharedGrid.zig`, `SharedGridSet.zig`, `sprite.zig`: cached render resources.
- `discovery.zig`, `CodepointMap.zig`, `CodepointResolver.zig`: lookup and fallback selection.
- `nerd_font_*.py`: font-table generation inputs and helpers.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change font selection | `discovery.zig`, `CodepointResolver.zig`, `library.zig` | Preserve fallback ordering and unavailable-font behavior. |
| Change shaping | `shape.zig`, `face.zig`, `opentype.zig` | Keep glyph advances, clusters, and ownership consistent. |
| Change glyph cache | `Atlas.zig`, `SharedGrid*.zig`, `sprite.zig` | Check invalidation and target renderer assumptions. |
| Change generated Nerd Font data | `nerd_font_codegen.py`, tables | Regenerate through the documented source path; do not edit output blindly. |

## CONVENTIONS
- Keep font handles and backing allocations owned by the library that created them.
- Preserve Unicode fallback, width, variation, and shaping behavior across target backends.
- Keep platform backends behind the font library boundary; callers consume portable results.

## ANTI-PATTERNS (THIS PROJECT)
- Do not cache a face or glyph using a key that omits the shaping/variation inputs.
- Do not assume a font exists on every target or silently substitute an unrelated fallback.
- Do not change generated font tables without recording the generation input and checking the diff.
