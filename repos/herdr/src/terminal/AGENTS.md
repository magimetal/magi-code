<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/terminal

## OVERVIEW
The newer terminal identity/state/runtime façade being migrated in front of the legacy pane-backed PTY implementation.

## STRUCTURE
- `id.rs`: stable terminal identity type.
- `state.rs`: pure terminal metadata and effective agent-state arbitration.
- `metadata.rs`: agent metadata reports and presentation values.
- `runtime.rs`: live runtime façade; currently delegates to `PaneRuntime`.
- `runtime_registry.rs`: server/app ownership of terminal runtimes.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change effective agent state | `state.rs` | Reconcile detection, hook authority, persisted session, and manual labels here. |
| Add metadata | `metadata.rs`, `state.rs` | Preserve report sequencing and public presentation semantics. |
| Change PTY lifecycle | `runtime.rs`, then `src/pane.rs` | Keep production callers on `TerminalRuntime` while migration continues. |
| Change runtime lookup | `runtime_registry.rs` | Respect server ownership and shutdown of detached runtimes. |

## CONVENTIONS
- `TerminalState` is pure state; it must remain testable without a live PTY.
- Full-lifecycle hook reports are authoritative while live; screen/process detection remains fallback or recovery according to the arbitration rules.
- Sequence numbers and session references prevent stale hook/metadata/process events from winning.
- Runtime methods expose the terminal contract while the implementation remains pane-backed.

## ANTI-PATTERNS (THIS PROJECT)
- Do not add a second source-of-truth for agent identity or effective status.
- Do not let stale reports clear newer hook authority or restored session identity.
- Do not make UI code depend on `PaneRuntime` when the terminal façade exposes the needed operation.
- Do not move pure arbitration into the runtime or PTY reader.
