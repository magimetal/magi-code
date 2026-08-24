<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/pty

## OVERVIEW
Platform PTY backends, reader/writer actors, resize/shutdown controls, and Unix wake/FD helpers.

## STRUCTURE
- `backend.rs`, `backend/`: create native PTYs and spawn child processes.
- `actor.rs`, `actor/`: owns PTY reader/writer threads and control channels.
- `fd.rs`: Unix descriptor duplication, close-on-exec/nonblocking flags, and wake pipes.
- `mod.rs`: compile-gated module boundary.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change PTY creation | `backend/` | Keep Unix and Windows backend implementations behind target cfgs. |
| Change I/O flow | `actor/` | Preserve separate input, resize/control, reader-exit, and shutdown paths. |
| Change wake behavior | `fd.rs` | Keep descriptors nonblocking, close-on-exec, and drained safely. |
| Change pane integration | `src/pane.rs` | The pane owns callbacks and terminal response ordering. |

## CONVENTIONS
- PTY I/O is isolated from app/UI code and communicates through bounded channels/callbacks.
- Reader callbacks parse bytes and return ordered terminal responses; they should not render UI.
- Shutdown first stops accepting writes, then signals control shutdown and lets ownership clean up.
- OS-only APIs are compile-gated at imports, modules, fields, and functions.

## ANTI-PATTERNS (THIS PROJECT)
- Do not block the app event loop on PTY reads or writes.
- Do not let a resize race send terminal responses out of order.
- Do not pass Unix FDs through Windows code paths or use cross-target `cfg!` for OS APIs.
- Do not duplicate PTY ownership without an explicit handoff/lifecycle contract.
