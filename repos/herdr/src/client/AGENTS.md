<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../AGENTS_CUSTOM.MD

# src/client KNOWLEDGE BASE

## OVERVIEW
Thin client-side transport and input adapter for attaching to the persistent Herdr server.

## STRUCTURE
- `mod.rs`: client connection, handshake, frame receive, render target, and lifecycle.
- `input.rs`: translates local terminal input into server/client protocol messages.
- `src/server/`: authoritative app state and PTY ownership; this module is disposable.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Connect or detach | `mod.rs` | Preserve handshake, capability checks, and clean disconnect. |
| Change client input | `input.rs`, `src/protocol/` | Keep key/mouse encoding aligned with wire types. |
| Change frame rendering | `src/server/render_stream.rs`, `src/protocol/` | Client receives frames; server owns render projection. |
| Change client sizing | `mod.rs`, `src/server/` | A client size must not resize shared panes for non-foreground clients. |

## CONVENTIONS
- Treat server messages, frame limits, and negotiated encodings as explicit contracts.
- Keep client-local terminal lifecycle cleanup on every success, error, and disconnect path.
- Use current public workspace/tab/pane IDs from responses; IDs are live and can compact.
- Test stdout/stderr and exit behavior through the real CLI when the wrapper contract changes.

## ANTI-PATTERNS (THIS PROJECT)
- Do not make a client disconnect stop the server or its PTYs.
- Do not bypass protocol version, capability, payload-size, or target validation.
- Do not mutate server-owned state from frame receive or render code.
- Do not duplicate the binary protocol as ad hoc JSON in this transport.
