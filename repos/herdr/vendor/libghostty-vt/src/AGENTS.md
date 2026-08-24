<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../../AGENTS_CUSTOM.MD

# vendor/libghostty-vt/src KNOWLEDGE BASE

## OVERVIEW
Ghostty's broad Zig source root. The libghostty-vt build consumes selected terminal, ABI, build, and platform modules while the vendored tree also contains wider Ghostty support code.

## STRUCTURE
- `terminal/`: parser, screens, pages, streams, protocol handlers.
- `terminal/c/`: C ABI wrappers; use its child guide.
- `lib/`: layout, enum, union, allocator, and target helpers.
- `build/`: build graph and output steps.
- `font/`: discovery, shaping, glyph, atlas, and embedded font support.
- `os/`: portable OS façade and target implementations.
- `benchmark/`, `inspector/`: focused tools with child guides.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| VT behavior | `terminal/` | Start at `main.zig`, `Terminal.zig`, `Parser.zig`, and `Screen.zig`. |
| ABI surface | `terminal/c/`, `lib/` | Keep C layout and ownership checks aligned. |
| Build outputs | `build/`, `../build.zig` | Use existing options and dependency wiring. |
| Fonts/platforms | `font/`, `os/` | Preserve target selection and resource ownership. |

## CONVENTIONS
- Keep module imports and target-specific declarations valid under the build options that consume them.
- Follow nearest child guidance; this file does not replace the terminal, build, font, OS, or ABI contracts.
- Keep generated tables, exported declarations, and build-produced artifacts on their owning generation path.

## ANTI-PATTERNS (THIS PROJECT)
- Do not make a local module change without checking its build target and downstream export.
- Do not import platform-only code into portable terminal or library paths.
- Do not bypass the vendored patch index when a source change is intentional.

## NOTES
Ghostty source rules govern this tree. Herdr's vendor JSON, patch index, and no-upstream-issue/PR rule remain in force from the vendor root.
