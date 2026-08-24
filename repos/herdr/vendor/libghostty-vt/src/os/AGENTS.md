<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../../../AGENTS_CUSTOM.MD

# vendor/libghostty-vt/src/os KNOWLEDGE BASE

## OVERVIEW
Portable OS façade and target implementations for environment, files, processes, paths, locale, desktop integration, shell, signals, and temporary resources.

## STRUCTURE
- `main.zig`: portable exports and target selection.
- `macos.zig`, `windows.zig`, `wasm.zig`: target-specific implementations.
- `linux`-oriented modules: `xdg.zig`, `systemd.zig`, `dbus.zig`, `cgroup.zig`, `desktop.zig`.
- Shared helpers: `env.zig`, `file.zig`, `path.zig`, `pipe.zig`, `shell.zig`, `TempDir.zig`, `string_encoding.zig`.
- `locale.c`/`locale.zig`, `mach.zig`, and `resourcesdir.zig`: native support boundaries.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add portable behavior | `main.zig`, shared helper | Define the contract before target adapters. |
| Change macOS/Windows behavior | matching target module | Keep imports and declarations target-gated. |
| Change config/runtime paths | `xdg.zig`, `path.zig`, `env.zig` | Preserve platform conventions and explicit fallback errors. |
| Change process/resource cleanup | `file.zig`, `pipe.zig`, `TempDir.zig`, target module | Keep ownership and shutdown paths visible. |

## CONVENTIONS
- Portable callers use owned, target-neutral values; OS handles stay inside adapters.
- Keep external command, environment, and filesystem reads bounded and explicit.
- Compile target-specific symbols only on the target that supplies them; use the build graph's target options.

## ANTI-PATTERNS (THIS PROJECT)
- Do not use a portable stub that silently succeeds for unsupported platform behavior.
- Do not import macOS, Windows, Linux, or WASM APIs into the common path.
- Do not leak native handles or unbounded environment/process output into terminal state.
