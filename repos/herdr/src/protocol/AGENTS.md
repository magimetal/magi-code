<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/protocol

## OVERVIEW
Binary server/client framing, version negotiation, semantic frame data, and terminal ANSI render encoding.

## STRUCTURE
- `wire.rs`: message enums, framing, handshake/version fields, frame limits, cells, and input payloads.
- `render_ansi.rs`: stateful diff/blit encoder from `FrameData` to host-terminal escape bytes.
- `mod.rs`: shared exports and protocol boundary.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change client/server messages | `wire.rs` | Update both endpoints, version expectations, and protocol fixtures. |
| Change frame rendering | `render_ansi.rs` | Preserve full redraw, diff, cursor, synchronized-output, and platform behavior. |
| Change frame limits | `wire.rs`, `src/server/` | Keep normal, graphics, and clipboard limits bounded end-to-end. |
| Change remote attach | `wire.rs`, `src/remote/unix.rs` | Remote transport uses the current negotiated protocol contract. |

## CONVENTIONS
- Compare the incompatibility marker with the latest released tag; update expectations and fixtures together.
- Length-prefixed frames are bounded before allocation or decode; graphics and clipboard payloads have separate caps.
- Semantic frames and terminal ANSI streams are explicit negotiated encodings, not interchangeable ad hoc bytes.
- Wire types stay explicit about client/server direction and serialization shape.

## ANTI-PATTERNS (THIS PROJECT)
- Do not change wire fields or enum tags without release comparison and fixture review.
- Do not accept unbounded length prefixes or allocate from attacker-controlled sizes.
- Do not mix newline JSON API messages with binary client/server frames.
- Do not make ANSI blitting mutate application state or bypass cursor/synchronized-output handling.
