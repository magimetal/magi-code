# Application service protocol

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

`magi-code --app service` starts a local application-service process for a native frontend. It reads the normal configuration and provider credentials, then accepts bounded JSONL requests over stdio.

Version 1 supports service discovery and streamed agent turns:

- `initialize`, `status`, and `capabilities` describe the service;
- `turn.start` runs one full agent turn; and
- `turn.cancel` requests cancellation of an active turn.

The service is not a persistent daemon, reconnect protocol, session-management API, or authentication-management API. Session IDs and turn IDs are opaque values returned by the service.

## Launch and streams

Launch the service as a child process:

```sh
magi-code --app service
```

`--app service` cannot be combined with normal prompt, print, TUI, provider, model, credential, color, theme, session, or subcommand arguments. Startup may create the normal runtime directories and generated settings schema. A turn creates or opens a session only after a valid `turn.start` request.

- **stdin:** newline-delimited JSON request records.
- **stdout:** protocol JSONL only. Responses and turn events are flushed as they are ready. No banner, prompt, progress, tool log, or diagnostic text is written here.
- **stderr:** startup and I/O diagnostics only. Provider and tool details are not exposed as service messages.
- **EOF:** cancels active turns, drains their workers, emits their terminal events when output is still available, and then ends the service.

A record may use `LF` or `CRLF`. Blank and malformed records produce a structured error and do not stop the loop. An over-limit record is discarded through its newline, produces `record_too_large`, and the next record is still processed. The adapter writes each outbound batch before processing the next input record; streamed turn events can be written between later request responses.

Before an outbound batch is written, the adapter validates and encodes every message in it. If a response or event is oversized, or an internal serialization failure occurs, the adapter stops with an I/O diagnostic and emits no replacement message. It never turns a correlated event into an uncorrelated response.

## Envelope

The protocol version is `1`. Field names are fixed and are not JSON-RPC names.

A request has this shape:

```json
{
  "protocol_version": 1,
  "kind": "request",
  "request_id": "req-1",
  "session_id": "opaque-session-1",
  "method": "turn.start",
  "payload": {}
}
```

`session_id` is optional. `request_id` and `method` are required. IDs are opaque strings; clients must not encode or infer filesystem paths, credentials, account identifiers, or session contents in them.

`request_id` is the correlation key and must be unique among requests currently in flight in this service process. Synchronous request IDs are released after their response is written. A `turn.start` ID remains reserved from acceptance through that turn's terminal event. Reuse while reserved returns `duplicate_request_id`.
For a parseable malformed record, duplicate checking takes precedence over decoder errors. An active safe `request_id` returns `duplicate_request_id`, preserves independently safe identity fields, and leaves the original reservation untouched. A fresh safe ID retains the decoder error and remains reserved until its response is written. Invalid JSON, record-too-large input, and records without a safe request ID are not correlated by `request_id`.

A response always has this shape. Unused optional fields are `null`.

```json
{
  "protocol_version": 1,
  "kind": "response",
  "request_id": "req-1",
  "session_id": "opaque-session-1",
  "method": "turn.start",
  "payload": {},
  "error": null
}
```

A successful response has `payload` and `error: null`. An error response has `payload: null` and an error object. A response uses the server's current protocol version, including when it reports an unsupported request version. Identity fields that cannot be safely extracted are `null`.

A service event has this shape:

```json
{
  "protocol_version": 1,
  "kind": "event",
  "event_id": "event-1",
  "request_id": "req-1",
  "session_id": "opaque-session-1",
  "event": "turn.assistant_delta",
  "payload": {}
}
```

Events are not responses and do not consume a request's response slot. `event_id`, `request_id`, and `session_id` are correlation values; clients must not interpret them as paths or durable filenames.

## Initialization and negotiation

The client must initialize before requesting status, capabilities, or turns. Send:

```json
{
  "protocol_version": 1,
  "kind": "request",
  "request_id": "init-1",
  "method": "initialize",
  "payload": {
    "supported_protocol_versions": [1],
    "requested_capabilities": []
  }
}
```

`supported_protocol_versions` must be non-empty and contain `1`. `requested_capabilities` is optional. Both lists contain at most 8 items. The currently supported capability names are `initialize`, `status`, `capabilities`, `turn.start`, and `turn.cancel`; requesting another name returns `unsupported_capability`.

A successful initialization response returns the complete advertised operation and event sets, the installed package version, and the fixed protocol limits. Initialization is repeatable. A failed initialization does not mark the service initialized.

## Operations

### `status`

Payload must be `{}` and initialization must have succeeded. The result is deliberately small:

```json
{
  "service": "ready",
  "provider_auth_ready": false
}
```

`provider_auth_ready` reports whether the configured shared provider can prepare authentication, including a refreshable local Codex credential where applicable. It does not identify the provider and never returns a token, API key, bearer header, account ID, authorization code, provider response, path, or session data. `service: "ready"` describes the running service; it does not mean provider authentication is ready.

The value is evaluated from the current shared auth and process environment on every initialized, valid `status` request. Provider selection remains fixed from startup, but readiness is not cached: missing or invalid credentials report `false`. If the protected shared auth store cannot be read, the correlated status response uses `internal_error` with its fixed sanitized message. This check only reads and classifies auth; it never refreshes credentials, mutates auth, or makes a network request.

### `capabilities`

Payload must be `{}` and initialization must have succeeded. The result lists the supported protocol version, operations, turn events, stdio transport, and the fixed limits object.

### `turn.start`

A start request uses the optional outer `session_id` and this payload:

```json
{
  "prompt": "Read the fixture and summarize it.",
  "options": {}
}
```

`prompt` must contain non-whitespace text. `options` is currently optional and must be an empty object; unknown option fields are rejected. Prompt, identity, nesting, and total payload limits apply before a turn is started.

Without `session_id`, the service creates a new durable session through the normal session manager. With an opaque existing `session_id`, it validates and replays the existing bounded session before activating it. An unavailable, unsafe, unreadable, or already-active session returns a request error and does not start a turn.

The successful response contains the assigned identities:

```json
{
  "turn_id": "opaque-turn-1",
  "session_id": "opaque-session-1",
  "status": "accepted"
}
```

The response is followed by one `turn.started` event. Its payload contains `turn_id`, `session_id`, and `status: "started"`.

After acceptance, the service runs the normal agent runtime: prompt preparation, configured provider selection, replay/context handling, configured built-in and MCP tools, skills, continuation behavior, cancellation checks, and durable session persistence. The service does not replace this path with a direct provider call. Tool, MCP, subagent, reasoning, and diagnostic activity remains an internal runtime concern in this slice; only assistant text deltas are exposed.

### `turn.assistant_delta`

Each accepted assistant text delta is sent as an ordered event:

```json
{
  "turn_id": "opaque-turn-1",
  "text": "partial assistant text"
}
```

Deltas retain the runtime sink order. The service applies the advertised string and total-text bounds rather than silently truncating output.

### `turn.cancel`

Send a request identifying an active turn:

```json
{
  "protocol_version": 1,
  "kind": "request",
  "request_id": "cancel-1",
  "method": "turn.cancel",
  "payload": {
    "turn_id": "opaque-turn-1"
  }
}
```

The successful response reports `status: "cancellation_requested"`. The active worker then observes cancellation through provider streaming, tools, continuation, and completion cleanup. A cancel for an unknown or already-terminal turn returns `unknown_turn`.

## Turn completion and ordering

Every started turn produces exactly one `turn.terminal` event, with one of these statuses:

- `completed` — the full turn completed;
- `cancelled` — explicit cancellation or stdio EOF stopped the turn; or
- `failed` — the runtime could not complete the turn for another reason.

The terminal payload always includes the authoritative assembled assistant text:

```json
{
  "turn_id": "opaque-turn-1",
  "session_id": "opaque-session-1",
  "status": "completed",
  "assistant_text": "The complete answer."
}
```

The service records the terminal outcome through the durable session boundary. Cancelled and failed turns retain the assistant text accepted before the stop, including partial text. Clients must use `assistant_text` as the final value; they must not require reconstructing it only by concatenating deltas.

For one turn, ordering is:

1. the `turn.start` acceptance response;
2. `turn.started`;
3. zero or more ordered `turn.assistant_delta` events; and
4. exactly one `turn.terminal` event.

No later event for that turn is emitted after `turn.terminal`. A cancellation response, when present, is a separate correlated response and does not replace the terminal event. If stdin closes, no cancellation response is possible, but the turn still resolves as cancelled before service shutdown when the output stream remains available.

## Errors and validation

Errors use stable codes and short fixed messages. Request data is never included in an error message.

| Code | Meaning |
| --- | --- |
| `invalid_json` | The record is not valid JSON. |
| `record_too_large` | The JSONL record exceeds the record limit. |
| `invalid_request` | The envelope is missing, has an unknown field, or has an invalid field type/value. |
| `payload_too_large` | The compact JSON payload exceeds its byte limit. |
| `limit_exceeded` | A nesting, field, string, identity, array, object, or negotiation limit was exceeded. |
| `unsupported_version` | The request version or initialization version set is unsupported. |
| `unsupported_capability` | Initialization requested an unsupported capability. |
| `unsupported_operation` | The method is not implemented. |
| `not_initialized` | Initialization has not completed successfully. |
| `invalid_payload` | A known operation received an invalid payload shape. |
| `duplicate_request_id` | The request ID is already used by an in-flight request. |
| `too_many_active_turns` | The service has reached its active-turn limit. |
| `session_busy` | The requested session already has an active turn. |
| `session_unavailable` | The requested session is missing, unsafe, unreadable, or outside the supported replay bounds. |
| `unknown_turn` | The turn ID is unknown or already terminal. |
| `internal_error` | A bounded service failure prevented handling the request. |

A request error means no turn started and therefore no terminal event is required. Once `turn.start` returns `accepted`, provider, tool, cancellation, disconnect, and runtime errors resolve through the single terminal event path.

Envelope and operation payloads reject unknown fields. Unsupported kinds, invalid types, malformed values, and unsupported methods fail with an error response rather than a panic. The adapter continues after request-level errors when framing can be recovered.

## Advertised limits

These limits are fixed in protocol version `1` and are returned in `initialize.payload.limits` and `capabilities.limits`:

| Field | Value | Applies to |
| --- | ---: | --- |
| `max_record_bytes` | `65536` | One input record or encoded output line, including its newline at the stdio boundary. |
| `max_payload_bytes` | `32768` | Compact UTF-8 JSON bytes for one payload. |
| `max_error_message_bytes` | `512` | One UTF-8 error message. Current messages are shorter and fixed. |
| `max_id_bytes` | `128` | Request, session, turn, and event correlation IDs. |
| `max_name_bytes` | `64` | Methods, capabilities, and event names. |
| `max_string_bytes` | `16384` | Any JSON string or object key, including a prompt or assistant text value. |
| `max_json_depth` | `32` | JSON container nesting and validation work. |
| `max_array_items` | `64` | Items in any JSON array. |
| `max_object_fields` | `64` | Fields in any JSON object. |
| `max_negotiation_items` | `8` | Protocol-version and requested-capability lists during initialization. |

Limits are checked before service dispatch. Input and output are rejected rather than silently truncated. The service uses bounded input, turn-event, and provider-cleanup workers; cancellation cleanup has a bounded join grace period and a wall-clock limit for abandoned provider reads.

## Client boundary

The client should depend only on this wire contract. It must not read `MC_HOME`, settings, auth files, session JSONL, provider payloads, or private runtime files to infer service state. Later service operations may provide other sanitized projections through this protocol.

The dispatcher is transport-neutral: the composition/adapter boundary injects advertised transport names, and stdio framing is the current adapter. Persistent sockets, reconnects, complete session management, authentication mutation, client tools, structured activity, and frontend UI integration are outside this slice.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
