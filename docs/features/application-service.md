# Application service protocol

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

`magi-code --app service` starts a local application-service process for a native frontend. It reads the normal configuration and provider credentials, then accepts bounded JSONL requests over stdio.

Version 1 supports service discovery, streamed agent turns, and authentication:

- `initialize`, `status`, and `capabilities` describe the service;
- `turn.start` and `turn.cancel` run and cancel agent turns;
- `auth.status`, `auth.login.start`, `auth.login.callback`, `auth.login.cancel`, and `auth.logout` manage shared authentication.

The service is not a persistent daemon, reconnect protocol, or session-management API. Session, turn, and login IDs are opaque values returned by the service.

## Launch and streams

Launch the service as a child process:

```sh
magi-code --app service
```

`--app service` cannot be combined with normal prompt, print, TUI, provider, model, credential, color, theme, session, or subcommand arguments. Startup may create the normal runtime directories and generated settings schema. A turn creates or opens a session only after a valid `turn.start` request.

- **stdin:** newline-delimited JSON request records.
- **stdout:** protocol JSONL only. Responses and turn events are flushed as they are ready. No banner, prompt, progress, tool log, or diagnostic text is written here.
- **stderr:** startup and I/O diagnostics only. Provider and tool details are not exposed as service messages.
- **EOF:** cancels active turns and login, drains their workers, emits terminal events when output is still available, and then ends the service.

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

`request_id` is the correlation key and must be unique among requests currently in flight in this service process. Synchronous request IDs are released after their response is written. A `turn.start` or `auth.login.start` ID remains reserved through its terminal event. Reuse while reserved returns `duplicate_request_id`.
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

The client must initialize before requesting status, capabilities, turns, or authentication. Send:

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

`supported_protocol_versions` must be non-empty and contain `1`. `requested_capabilities` is optional. Both lists contain at most 8 items. Supported capability names are the operations listed above; requesting another name returns `unsupported_capability`. An empty list discovers all operations without requesting each individually.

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

### Authentication

All auth requests require initialization and must omit `session_id`. Unknown payload fields are rejected. Auth uses the resolved `MC_HOME` shared store; clients never read or write the store themselves.

#### `auth.status`

Payload: `{}`. The response contains a `providers` array, including `openai-codex`, `anthropic`, and custom providers configured at service startup. Each entry has:

```json
{"provider_id":"openai-codex","auth_method":"oauth","source":"shared_store","readiness":"missing","ready":false}
```

- `auth_method`: `oauth`, `api_key`, or `none`.
- `source`: `shared_store`, `environment`, or `none`. Environment values and variable names are not returned.
- `readiness`: `ready`, `missing`, or `needs_login`; `ready` is the matching boolean. Refreshable Codex credentials count as ready; this does not guarantee a future refresh succeeds.
- Codex uses the shared OAuth record. Anthropic prefers a nonempty `ANTHROPIC_API_KEY`, otherwise its shared API-key record. Custom providers use their configured environment variable or no-auth mode; no-auth providers are ready without credentials.

Every request reads current auth and environment readiness without refreshing or making a network request. Malformed or unreadable storage returns a fixed `internal_error`, not file contents or a path. Provider configuration remains fixed until restart.

#### Codex login

1. Send `auth.login.start` with `{"provider_id":"openai-codex"}`. Its response contains `login_id`, `provider_id`, and `status:"started"`. Only one login runs per service. Other providers return `provider_unavailable`; an active login returns `auth_busy`.
2. Receive `auth.login.progress` events correlated to the **start request**, with `session_id:null`. Payloads contain `login_id`, `provider_id`, and `state`. The first state, `authorization_url`, also includes the bounded transient `url` and `open_browser:true`. This is a request for the client to offer browser opening, display, or copying; the service does not launch a browser itself.
3. `waiting` follows. The existing loopback listener waits up to five minutes. If loopback is unavailable, manual submission remains available. Submit `auth.login.callback` with `{"login_id":"<id>","input":"<final redirect URL or code>"}`. Input is nonempty, at most 4096 bytes, accepted once, and never echoed. A successful response says `status:"submitted"`; it does not mean the callback was valid.
4. `callback_received` precedes callback validation; `callback_accepted` follows successful validation. Redirect URLs must match the attempt's OAuth state. Bare codes use the existing manual-code flow and remain tied to the selected login ID.
5. Exactly one `auth.login.terminal` event ends the flow and releases the start request ID. It contains `cleanup_complete:true` after worker cleanup. Successful exchange and storage commit produce `state:"exchange_succeeded"`.

Terminal failures are fixed labels: `callback_timeout`, `callback_failed`, `exchange_failed`, `auth_changed`, `storage_failed`, or `internal_error`. No underlying provider response or callback text is included. A rejected callback ends that flow; start another login to retry.

Send `auth.login.cancel` with `{"login_id":"<id>"}` to receive `status:"cancellation_requested"`. Wait for the terminal event, normally `state:"cancelled"`; cancellation is not itself a terminal outcome. A storage commit that already won the race may still finish successfully. An in-progress exchange finishes within its existing bounded network timeout before cleanup. Unknown or finished IDs return `unknown_login`; repeated callback submission returns `auth_busy` while the login remains active.

Auth events and callback requests are transient: never put them in client logs or durable session/settings data. The authorization URL is the sole URL-bearing auth event. Access tokens, refresh tokens, API keys, account IDs, authorization codes, raw callback URLs, bearer headers, raw provider responses, and auth-file paths/content are absent from all auth responses and events. Callback input is consumed only inside the login flow.

#### `auth.logout`

Payload: `{"provider_id":"anthropic","confirmed":true}`. Missing or false confirmation returns `confirmation_required`; an unknown provider returns `provider_unavailable`. Success contains `provider_id`, `status:"logged_out"`, `removed`, and `environment_unchanged:true`.

Logout removes only that provider's local record and preserves unrelated records. It does not unset environment variables, revoke remote credentials, or undo credentials already handed to an active turn. New Anthropic turns reread the store; an environment-backed provider can remain ready after local logout. Codex logout also requests cancellation of the service's active login.

Protected auth writes retain permissions, atomic replacement, and cross-process locking. Logout advances the provider generation even if its record is absent. Login commits only against the generation observed at start, so concurrent logout, login, or refresh can cause `auth_changed` instead of overwriting newer state. Fresh login never inherits another account's refresh token. Refresh remains internal to provider execution with its existing generation checks; there is no service refresh operation.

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
| `auth_busy` | A login is already active or its callback has already been submitted. |
| `unknown_login` | The login ID is unknown or already terminal. |
| `provider_unavailable` | The provider does not support this auth operation. |
| `confirmation_required` | Logout needs explicit confirmation. |
| `internal_error` | A bounded service failure prevented handling the request. |

A rejected start request creates no worker and needs no terminal event. Once a turn or login start succeeds, its lifecycle ends through one terminal event. Errors on later callback or cancellation requests do not replace that active worker's terminal event.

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

The dispatcher is transport-neutral: the composition/adapter boundary injects advertised transport names, and stdio framing is the current adapter. Persistent sockets, reconnects, complete session management, client tools, structured activity, and frontend UI integration are outside this slice.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
