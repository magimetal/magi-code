<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../AGENTS_CUSTOM.MD`-->
# vendor/libghostty-vt/src/inspector KNOWLEDGE BASE

## OVERVIEW
ImGui/dcimgui developer tool for inspecting and modifying terminal state; it integrates with `Surface` and is not a second terminal implementation.

## STRUCTURE
- `Inspector.zig`: inspector state and UI integration.
- `main.zig`: package wiring and declaration coverage.
- `widgets/`: inspector-specific widget code.
- `units.zig`: measurement and unit helpers.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change inspector state/UI | `Inspector.zig` | Preserve active context, docking, renderer wakeups, and terminal ownership. |
| Add declaration coverage | `main.zig` | Keep package wiring and `refAllDecls` coverage aligned. |
| Change a widget | `widgets/` | Use the existing ImGui context and embedded font path. |
| Change generated C API usage | root cache, `dcimgui.h` | Find the newest header with `find . -type f -name dcimgui.h`. |

## CONVENTIONS
- Use upstream `imgui_demo.cpp` for complete widget patterns; do not invent incompatible context/lifetime assumptions.
- On macOS, verify API usage with `-Demit-macos-app=false` when the app bundle is not needed.
- There are no package-specific unit tests; declaration coverage and the applicable build are the test seam.

## ANTI-PATTERNS (THIS PROJECT)
- Do not access widgets without an active ImGui context.
- Do not make inspector rendering own terminal state or skip renderer wakeups.
- Do not open upstream issues/PRs from this vendored snapshot or create insulting files.

## NOTES
Keep inspector-only edits out of the libghostty-vt public ABI unless the export is intentional.
