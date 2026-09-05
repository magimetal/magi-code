# Output guide

## Scope

Defines runtime output events, display redaction, and CLI transcript renderers.

## Where to look

| Task | Path |
| --- | --- |
| Event contracts | `events.rs`, `mod.rs` |
| Sensitive text and terminal controls | `redaction.rs` |
| Renderer exports and Fast observation ordering | `renderers/mod.rs` |
| CLI tool/activity summaries | `renderers/cli.rs` |
| Plain transcript | `renderers/plain.rs` |
| Styled transcript | `renderers/rich.rs` |

## Local rules

- `OutputEvent` is not a session record or provider request. In particular, Fast telemetry is local-only.
- Preserve `StreamingRedactor` state across deltas; a secret may span chunks. Flush/reset the appropriate stream at hard boundaries before non-stream rows.
- Redaction and terminal-control sanitization are distinct. Apply display sanitization before writing or styling untrusted text.
- Plain and rich renderers must preserve event/completion order. Plain output must not depend on color support.
- Keep status labels and pending summaries in renderer code, not provider conversations or durable session data.
- Fast observations are ordered by run/accept sequence and warnings are deduplicated; late events must not overwrite newer observations.
- Renderers project accepted events. They do not decide whether the agent may commit a stream delta.
