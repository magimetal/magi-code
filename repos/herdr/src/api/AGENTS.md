<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/api

## OVERVIEW
Newline-delimited JSON local socket API used by CLI wrappers, integrations, tests, and agents controlling a live Herdr server.

## STRUCTURE
- `schema.rs` and `schema/`: typed methods, params, responses, events, targets, and read formats.
- `server.rs`: listener, per-connection request loop, timeouts, and socket permissions.
- `client.rs`: request/response client and event stream consumer.
- `event_hub.rs`, `subscriptions.rs`, `wait.rs`: event fan-out, subscriptions, and output/status waits.
- `status.rs`: runtime status inspection.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a public method | `schema.rs`/`schema/`, then `src/app/api/` | Keep the method typed end-to-end. |
| Change request transport | `server.rs`, `client.rs` | Preserve line framing, bounded input, and timeouts. |
| Add event waiting | `subscriptions.rs`, `wait.rs` | Match the documented event/status semantics. |
| Change live status | `status.rs` | Keep it safe when no server or socket exists. |

## CONVENTIONS
- JSON is the public local control contract; CLI commands are wrappers over this API where possible.
- Use explicit serde names and structured `ResponseResult`/`EventData` variants.
- Check current target IDs through app helpers; live IDs are compact and not durable.
- Keep socket files private and remove them only when their recorded identity matches.
- Preserve response timeouts and bounded initial request/stream writes.

## ANTI-PATTERNS (THIS PROJECT)
- Do not silently change method names, fields, enum tags, or error codes.
- Do not reuse the binary server/client framing from `src/protocol` for this newline JSON API.
- Do not turn subscriptions or waits into unbounded polling or an unbounded event buffer.
- Do not expose internal state that is not represented by the public schema.
