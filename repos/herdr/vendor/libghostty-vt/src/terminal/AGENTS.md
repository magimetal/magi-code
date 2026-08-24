<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../../../AGENTS_CUSTOM.MD

# vendor/libghostty-vt/src/terminal KNOWLEDGE BASE

## OVERVIEW
Ghostty's VT terminal core: parsing, screen/page storage, cursor and modes, streams, selection, rendering, OSC/CSI handling, and terminal protocols.

## STRUCTURE
- `Parser.zig`, `parse_table.zig`, `UTF8Decoder.zig`: input decoding and state-machine dispatch.
- `Terminal.zig`, `Screen.zig`, `ScreenSet.zig`: terminal state and visible/alternate screens.
- `PageList.zig`, `page.zig`, `bitmap_allocator.zig`: scrollback storage, rows, and allocation.
- `stream.zig`, `stream_terminal.zig`, `ansi.zig`, `csi.zig`, `dcs.zig`, `osc.zig`: byte streams and escape families.
- `kitty.zig`, `mouse.zig`, `focus.zig`, `modes.zig`, `render.zig`, `Selection*.zig`: protocol and presentation behavior.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Parse a sequence | matching parser module, `Parser.zig` | Preserve state transitions, recovery, and ordered responses. |
| Change screen/scrollback | `Terminal.zig`, `Screen.zig`, `PageList.zig`, `page.zig` | Check resize, cursor, alternate-screen, and history invariants. |
| Change public behavior | `main.zig`, `lib.zig`, `terminal/c/` | Keep library exports and C ABI layers aligned. |
| Change rendering data | `render.zig`, `style.zig`, `color.zig` | Preserve cell attributes and dirty-region semantics. |

## CONVENTIONS
- Keep parser state mutation inside terminal modules; consumers read explicit snapshots or render data.
- Treat resize and scrollback arithmetic as safety-sensitive; preserve checked bounds and regression coverage.
- Keep protocol handlers narrow and composable; do not let UI/application policy leak into the VT core.

## ANTI-PATTERNS (THIS PROJECT)
- Do not derive terminal state from rendered text after the fact.
- Do not use unchecked arithmetic for cursor, page, row, column, or allocation bounds.
- Do not change a C-visible terminal type here without the `terminal/c` and header propagation.
- Do not reorder terminal responses or make alternate-screen state implicit.

## NOTES
The Herdr vendored patch index covers intentional terminal fixes. Check it before changing a patched path and preserve its verification/removal lifecycle.
