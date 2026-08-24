<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/pane

## OVERVIEW
Legacy pane-backed terminal runtime: process/PTY lifecycle, Ghostty terminal state, input encoding, OSC handling, scrollback, handoff, and detection integration.

## STRUCTURE
- `src/pane.rs`: `PaneRuntime`, shell selection, PTY actor ownership, process probes, lifecycle, and handoff.
- `terminal.rs`: Ghostty-backed parsing/rendering, dirty patches, screen snapshots, scrollback, cursor, and mouse state.
- `input.rs`: terminal key/mouse encoding and alternate-scroll decisions.
- `agent_detection.rs`: process/screen acquisition, confirmation, causality, and state-change publication.
- `state.rs`: pane-local serializable/runtime state.
- `osc.rs`, `kitty_keyboard.rs`, `xtgettcap.rs`: terminal protocol side effects and capability tracking.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Spawn or stop a pane | `src/pane.rs` | Keep shell/CWD/env selection and process cleanup together. |
| Parse terminal output | `terminal.rs` | Feed bytes through Ghostty and preserve ordered responses. |
| Change agent detection timing | `agent_detection.rs`, `src/pane.rs` | Keep PTY causality and screen evidence separate. |
| Add terminal input support | `input.rs`, `kitty_keyboard.rs` | Preserve pane terminal identity (`xterm-256color`/truecolor). |
| Change handoff | `src/pane.rs`, `src/server/handoff.rs` | Preserve paused readers, duplicated FDs, and ownership transfer. |

## CONVENTIONS
- A pane is a real child process behind a PTY, not a rewritten agent transcript.
- The terminal parser owns screen/scrollback snapshots; detection consumes narrow snapshots and process probes.
- State-change delivery waits for queue capacity when correctness requires it; do not drop semantic transitions.
- Use the test constructors and fake channels in `PaneRuntime` tests instead of depending on an external shell.
- `TerminalRuntime` is the production façade; keep new callers out of this implementation detail during migration.

## ANTI-PATTERNS (THIS PROJECT)
- Do not detect agents from the entire scrollback or the user's scrolled viewport.
- Do not block the PTY reader thread on state publication or UI work.
- Do not write terminal responses out of order or bypass the parser's input state.
- Do not release or kill a child during handoff before the new owner has acknowledged it.
- Do not hand-edit generated Ghostty bindings; the FFI boundary is in `src/ghostty/` and the vendored source is separate.
