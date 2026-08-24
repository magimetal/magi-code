<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../AGENTS_CUSTOM.MD

# src KNOWLEDGE BASE

## OVERVIEW
Runtime root for Herdr's CLI, app loop, terminal ownership, TUI, server/client split, persistence, and platform boundaries.

## STRUCTURE
- `main.rs`, `cli.rs`, `cli/`: startup, modes, command wrappers.
- `app/`: state, actions, event loop, input, API application.
- `pane/`, `terminal/`, `pty/`: PTY lifecycle, Ghostty state, input, handoff.
- `ui/`, `client/`, `server/`: rendering surfaces, thin clients, persistent owner.
- `api/`, `protocol/`, `persist/`, `workspace/`: control, wire, restore, and layout seams.
- `detect/`, `integration/`, `platform/`, `remote/`, `ghostty/`: evidence, hooks, OS, SSH, and FFI.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Startup or CLI mode | `main.rs`, `cli.rs`, `cli/` | Keep parsing and dispatch thin. |
| Pure behavior | `app/state.rs`, `app/actions.rs`, `layout.rs`, `workspace.rs` | Test without live PTYs. |
| Runtime lifecycle | `app/runtime.rs`, `pane.rs`, `server/`, `pty/` | Preserve ownership and shutdown paths. |
| Rendering/input | `ui.rs`, `ui/`, `app/input/`, `client/` | Geometry is prepared before draw or hit test. |
| External contracts | `api/`, `protocol/`, `persist/`, `integration/` | Update schemas, fixtures, and migration markers together. |

## CONVENTIONS
- Keep application state, runtime effects, and render projection in separate seams.
- Route worker results through app events; workers do not mutate app state directly.
- Keep target-specific behavior in `platform/` and compile-gate imports, functions, and fields.
- Read the nearest subsystem guide before crossing API, PTY, terminal, protocol, or vendor boundaries.

## ANTI-PATTERNS (THIS PROJECT)
- Do not put PTY I/O, terminal parsing, or ratatui drawing in pure state modules.
- Do not add a second source of truth for terminal identity, agent status, or workspace IDs.
- Do not hand-edit generated FFI bindings or bypass the owning protocol/persistence seam.
- Do not use production `unwrap()` for user, process, filesystem, or wire failures.

## NOTES
The root guide owns release, worktree, commit, documentation, and vendor workflow. This guide narrows those rules to runtime module boundaries; child guides narrow them again.
