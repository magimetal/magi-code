<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/platform

## OVERVIEW
OS-specific process inspection, CWD lookup, signals, clipboard, input-source handling, and capability reporting.

## STRUCTURE
- `mod.rs`: portable data types, capability flags, bounded reads, and the platform boundary.
- `linux.rs`: `/proc`, process groups, signals, and Linux clipboard/process behavior.
- `macos.rs`: process/TTY behavior, clipboard, and Carbon input-source switching.
- `windows.rs`: Windows process inspection, shell/clipboard behavior, and termination.
- `fallback.rs`: explicit behavior for other targets.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add OS process behavior | target module | Match the portable `ForegroundJob`/`ForegroundProcess` contract. |
| Change prefix input source | `mod.rs`, `macos.rs` | Keep the trait seam testable from `App`. |
| Change capabilities | `mod.rs` | Gate feature availability by target, not by scattered callers. |
| Change signals/clipboard | target module | Preserve bounded reads and safe error handling. |

## CONVENTIONS
- Keep OS APIs and substantial target behavior inside this boundary.
- Use `#[cfg(...)]` on imports, modules, functions, fields, and match arms so invalid code is not compiled.
- Return portable data to detection and app code; do not leak OS handles into core state.
- Limit external command/reader output before using it for process or clipboard decisions.

## ANTI-PATTERNS (THIS PROJECT)
- Do not move platform branches into product logic just to avoid a small adapter.
- Do not use `cfg!` when one branch contains target-only APIs.
- Do not parse unrestricted process or clipboard output.
- Do not claim remote, handoff, or direct-attach support without updating capability reporting and tests.
