<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/remote

## OVERVIEW
Unix SSH thin-client launcher and stdio bridge for attaching a local terminal to a remote Herdr server.

## STRUCTURE
- `unix.rs`: remote argument parsing, binary preparation/update, SSH invocation, forwarding bridge, reattach, and remote shutdown checks.
- The module is target-gated from `src/main.rs`; Windows remote mode is explicitly unsupported.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Parse remote flags | `unix.rs` near `extract_remote_args` | Validate target, duplicate flags, keybinding mode, and `--handoff`. |
| Change SSH launch | `unix.rs` remote preparation/command helpers | Preserve user SSH config and fallback keepalive behavior. |
| Change local/remote bridge | `unix.rs` bridge listener/forwarding code | Keep bridge sockets private and bounded. |
| Change remote update/handoff | `unix.rs` preparation and shutdown checks | Coordinate with `src/server/handoff.rs` and `src/protocol`. |

## CONVENTIONS
- Remote attach is a thin client; server and PTYs remain on the remote host.
- `--remote-keybindings` explicitly selects local or server keybindings.
- The bridge uses the current protocol contract and validates the remote target before constructing commands.
- Reattach preserves session name, keybinding mode, and handoff choice.

## ANTI-PATTERNS (THIS PROJECT)
- Do not pass an unchecked remote target or duplicate remote flags into SSH commands.
- Do not create world-readable forwarding sockets or leave bridge files after failure.
- Do not implement remote mode in Windows paths without a supported transport design.
- Do not stop a remote server before requested handoff/shutdown state is confirmed.

## NOTES
Remote protocol and handoff changes need matching server, client, and fixture review.
