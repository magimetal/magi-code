<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/server

## OVERVIEW
Owns the persistent headless server: restored workspaces and PTYs, local sockets, clients, virtual rendering, and live handoff.

## STRUCTURE
- `headless.rs`: server event loop, restore, virtual ratatui frames, and client input/render routing.
- `client_accept.rs`, `client_transport.rs`, `clients.rs`: binary client connections and per-client state.
- `render_stream.rs`: frame delivery and render-target bookkeeping.
- `autodetect.rs`: decide whether launch should start, attach to, or reuse a server.
- `handoff.rs`: Unix live server replacement and rollback/commit protocol.
- `socket_paths.rs`, `terminal_attach.rs`: socket ownership and direct terminal attachment.
- `keybindings.rs`, `notifications.rs`, `clipboard_image.rs`: client-facing policy and payload bridges.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change server lifecycle | `headless.rs` | Preserve operation after client disconnect and explicit stop behavior. |
| Change app-client frames | `client_transport.rs`, `render_stream.rs` | Coordinate with `src/protocol` and multi-client sizing tests. |
| Change startup detection | `autodetect.rs` | Keep stale socket and live-server checks safe. |
| Change live update handoff | `handoff.rs`, `headless.rs` | Treat import, ownership, commit, and rollback as one protocol. |
| Change direct attach | `terminal_attach.rs` | Keep terminal-target routing separate from the full app client. |

## CONVENTIONS
- The server owns PTYs and app state; clients are disposable views/input transports.
- Render per client size without resizing shared pane runtimes for non-foreground clients.
- Bound frame, graphics, clipboard, FD, and replay payloads before accepting them.
- Remove socket files only when ownership identity proves they belong to this server.
- Keep Unix-only accept/handoff code compile-gated; Windows support uses its explicit capabilities.

## ANTI-PATTERNS (THIS PROJECT)
- Do not make client disconnect terminate the server or its panes.
- Do not let a non-foreground client resize the shared terminal runtime.
- Do not replace handoff rollback with best-effort cleanup that can lose pane ownership.
- Do not bypass protocol version/capability checks or socket permission/ownership checks.
