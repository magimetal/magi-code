<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../../../AGENTS_CUSTOM.MD

# vendor/libghostty-vt/src/build KNOWLEDGE BASE

## OVERVIEW
Zig build modules that assemble Ghostty executables, libraries, benchmarks, resources, documentation, and cross-target artifacts.

## STRUCTURE
- `main.zig`: top-level build options and step wiring.
- `Config.zig`, `SharedDeps.zig`, `GhosttyZig.zig`: options, dependencies, and module construction.
- `GhosttyLibVt.zig`, `GhosttyLib.zig`: library and C/WASM output steps.
- `GhosttyBench.zig`, `GhosttyFrameData.zig`, `GhosttyResources.zig`: focused tools and generated resources.
- `LipoStep.zig`, `XCFrameworkStep.zig`, `LibtoolStep.zig`: platform packaging helpers.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a build option | `main.zig`, `Config.zig` | Thread it through the consuming step; do not leave dead flags. |
| Change libghostty-vt output | `GhosttyZig.zig`, `GhosttyLibVt.zig` | Keep normal, C, shared/static, and WASM paths aligned. |
| Change benchmark build | `GhosttyBench.zig` | Preserve generated corpus versus measured binary separation. |
| Change packaging | `XCFrameworkStep.zig`, `LipoStep.zig`, `LibtoolStep.zig` | Keep target architecture and install metadata consistent. |

## CONVENTIONS
- Build steps own their output and dependency edges; prefer existing helpers over parallel ad hoc commands.
- Keep release/debug optimization and target selection explicit in the option path.
- Validate generated headers, libraries, and resource paths at the step that emits them.

## ANTI-PATTERNS (THIS PROJECT)
- Do not bypass `main.zig` option validation with environment-only behavior.
- Do not make CMake or packaging imply a build path that the Zig graph does not produce.
- Do not change an output name or ABI artifact without checking consumers and install steps.

## COMMANDS
- `zig build -Demit-lib-vt`
- `zig build test-lib-vt -Dtest-filter=<filter>`
- `zig build -Demit-lib-vt -Dtarget=wasm32-freestanding -Doptimize=ReleaseSmall`
