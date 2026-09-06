# RFC-0002: Persistent application-service protocol

Status: **In-process coordinator and private Unix adapter implemented; platform release gates pending.** Wire version: **2**. See the [core boundary](../features/persistent-service-core.md), [Unix launch contract](../features/unix-daemon.md), and [release evidence](../features/persistent-backend-readiness.md). Tracks [#501](https://github.com/magimetal/magi-code/issues/501), [#502](https://github.com/magimetal/magi-code/issues/502), [#503](https://github.com/magimetal/magi-code/issues/503), and [#505](https://github.com/magimetal/magi-code/issues/505). Parent: [#500](https://github.com/magimetal/magi-code/issues/500).

## Scope and version boundary

This is the normative contract for the local persistent service in the existing binary. Version 2 is selected only on the private Unix socket transport (`unix`). The shipped [version 1 stdio contract](../features/application-service.md) stays unchanged, including EOF and active `session.close` cancellation. The transport-independent core advertises no transport; only the Unix adapter advertises `unix`. There is no v1 fallback on a persistent connection and no reinterpretation of v1 initialization.

The same binary and runtime own execution. No reboot/logout/crash continuation, automatic resend of uncertain mutations, durable activity replay, live viewers, simultaneous controllers, approvals, steering, injected tools/skills, root service, remote TCP, or live Mission Control takeover. Socket permissions, trusted executable launch and platform release tests belong to #503/#505, not this artifact.

The v1 sections **Evolution and consumer decoding**, **Authentication**, **Catalogs and configuration**, **Sessions** (durable list/replay DTOs only), **Live turn activity**, and **Errors and validation** supply unchanged domain value/DTO rules wherever explicitly reused below. This RFC overrides connection lifetime, reservations, session control, event envelopes, and completion. Unknown request members remain errors; bounded optional output members remain allowed; unknown semantic enum values/events are not optional extensions.

## Identities and authority

All wire IDs are opaque strings of 1–128 UTF-8 bytes, compared by exact equality, never interpreted as paths, timestamps or counters. Server IDs are unpredictable and never reused in their scope. Client operation IDs must be randomly generated with at least 128 bits of entropy. They are not credentials. Neither discovery nor outcome lookup exposes grants, credentials, auth URLs/codes, prompt text, or tool output.

| Identity | Scope and meaning |
| --- | --- |
| `instance_id` | Fresh random identity at every daemon start; binds all live state and execution evidence. |
| `workspace_id` | Stable opaque identity derived locally from canonical workspace identity; not a path. |
| `state_root_id` | Stable opaque identity for the resolved shared state root (`MC_HOME` resolution before settings reads). |
| daemon singleton | The pair of canonical workspace and resolved state root, established at launch, not chosen by the first client. Symlink aliases resolve to the same pair. Paths/identities must not change under a running daemon. |
| `connection_id` | Fresh identity for one initialized socket; never reused on reconnect. |
| `session_id` | Durable session identity, reusable across instances; not evidence that a live turn survived. |
| `grant_id`, `generation` | Per-session control token and positive integer generation, bound to instance + connection + session. Only a successful claim returns the token. Allocate from one daemon-wide increasing counter on every claim and revocation; session generations may skip values. This constant-space counter survives actor removal, never wraps, and resets only with a fresh instance. |
| `turn_id` | One accepted turn in one instance; independent of the connection that started it. |
| `operation_id` | Client-generated identity for one immutable mutation intent in an instance. Request retries are not a new execution identity. |
| `request_id` | Connection-scoped response correlation only. Reserved until the response is written or the connection closes, **not** until turn/login terminal. |
| `event_id` | Unique in an instance; not an ordering or replay cursor. |
| `live_sequence` | Session-wide integer ordering of live transitions; independent of v1 per-turn `sequence` and durable replay cursors. |

A canonical workspace singleton is not workspace execution exclusion. Distinct sessions may run concurrently, including standalone CLI sessions. The authoritative cross-process filesystem writer lease is keyed by resolved state root + durable session, shared by daemon, stdio and Mission Control. A control grant is frontend authority, not that lease. Only the lease holder writes a session. Mission Control reports busy rather than attaching as a live writer, and may acquire only after release. No lock stealing, alternate version singleton, busy restart or upgrade.

## Wire envelopes and initialization

JSONL framing and input recovery follow v1. Each ordinary request has exactly these fields; nullable fields are required here (unlike v1):

```json
{"protocol_version":2,"kind":"request","request_id":"r1","instance_id":"daemon-A","connection_id":"connection-A","session_id":"session-A","operation_id":"operation-A","control":{"grant_id":"grant-A","generation":1},"method":"turn.start","payload":{"prompt":"Invented question"}}
```

`control` is either the shown object or null. Read-only operations use `operation_id:null`; every mutation requires a nonnull operation ID. `session_id` and `control` are nonnull only where the operation table requires them. Request method/payload fields are strict. Integers are JSON integers in 0..9007199254740991, never booleans; generations start at 1. Exhaustion refuses new work with `limit_exceeded`, never wraps.

A response echoes all request identity fields except `control` (never echo a grant), with `kind:"response"`, `method`, `payload` and `error`. Successful responses require valid correlation, `payload` and `error:null`; failures have `payload:null` and `error:{"code":"stale_grant","message":"Control is no longer valid."}`. Unsafe/unextractable correlation is null as in v1. Response `instance_id`/`connection_id` identify the serving daemon/socket, even on `stale_instance`/`stale_connection`; clients must validate them before applying any result.

An event has `protocol_version`, `kind:"event"`, `instance_id`, `connection_id`, `event_id`, `session_id`, `operation_id`, `grant_generation`, `live_sequence`, `event`, and `payload`. No `request_id`: a later connection need not know the initiating request. Session events use the **recipient's current** grant generation; operation ID identifies the originating turn mutation. Auth events use null session, grant generation and live sequence, and the initiating login's operation ID. The existing six event names and domain payloads are retained: `turn.started`, `turn.assistant_delta`, `turn.activity`, `turn.terminal`, `auth.login.progress`, `auth.login.terminal`. No implicit subscriptions.

First request must be `initialize`, with instance, connection, session, operation and control all null, and payload `{"supported_protocol_versions":[2],"requested_capabilities":[]}`. Response payload contains:

- `protocol_version:2`, `server_name:"magi-code"`, `server_version` (package string);
- `instance_id`, `connection_id`, `workspace_id`, `state_root_id`;
- `limits` and `capabilities` with identical `limits`, `protocol_versions:[2]`, `transports:["unix"]`, the complete operation/event sets below and the v1 activity object (including all unsupported flags false).

Envelope identities match the payload's fresh instance/connection. Unsupported version/capability and malformed input use v1 errors without admission. Initialize once per connection; a second attempt returns `already_initialized` without changing state. All other routes require initialization. Before any mutation, the client waits for success and validates transport, expected workspace/state-root identity from trusted launch/discovery, version, required operations, **entire event set**, activity flags and every required bound against independent local limits. Unsafe output capacity or unknown event means local incompatibility and zero mutations, not a server rejection. No pipelined mutation before preflight. An incompatible busy daemon must not be restarted or bypassed by launching a parallel version.

## Operation catalogue

These 22 names form the complete v2 operation set. `{}` means an empty object. Reused v1 DTOs retain exact field/null/error semantics unless an override here names the field. Every read requires null operation/control. Every mutation requires an operation ID. `S` means required envelope session, `G` means required current control. All other envelope session/control values must be null.

| Method | Access | Request payload → success payload |
| --- | --- | --- |
| `initialize` | handshake | As above. |
| `status` | read | `{}` → v1 status fields plus `instance_id`, `workspace_id`, `state_root_id`, `connected_clients`, `admitted_operations` (includes cleanup). |
| `capabilities` | read | `{}` → initialization's complete capability object. |
| `session.list` | read | v1 durable list request/result, not live ownership evidence. |
| `session.create` | mutation | v1 create payload → `{"session_id":S}`. Creates durably but does not claim. |
| `session.active` | read | `{}` → `{"sessions":[{"session_id":S,"controlled":true,"phase":"running","turn_id":T}]}`. Entire bounded live registry, sorted by session ID; no paging, text, owners or grants. |
| `session.claim` | mutation, S | `{}` → `{"grant_id":G,"generation":N,"snapshot":Snapshot}`. Acquires control and atomically attaches; no separate open/attach/viewer operation. |
| `session.detach` | mutation, S G | `{}` → `{"status":"detached"}`. Revokes control, never cancels. |
| `session.replay` | read, S | v1 replay request/result. Durable conversation only; allowed without control, with normal busy/bounds protection. Never returns live activity. |
| `turn.start` | mutation, S G | `{"prompt":string}` → `{"turn_id":T,"status":"accepted"}`. No implicit session creation. |
| `turn.cancel` | mutation, S G | `{"turn_id":T}` → `{"turn_id":T,"session_id":S,"status":"cancellation_requested"}`. Explicit UI **Stop** only; never infer from disconnect/detach. |
| `operation.lookup` | read | `{"target_instance_id":I,"operation_id":O}` → Outcome below. |
| `auth.status` | read | v1 DTO. |
| `auth.login.start` | mutation | v1 DTO. |
| `auth.login.callback` | mutation | v1 DTO; login must belong to this connection. |
| `auth.login.cancel` | mutation | v1 DTO; login must belong to this connection. |
| `auth.logout` | mutation | v1 DTO. |
| `catalog.providers` | read | v1 DTO. |
| `catalog.models` | read | v1 DTO. |
| `catalog.refresh` | mutation | v1 DTO. |
| `config.get` | read | v1 effective/saved settings DTO. |
| `config.set` | mutation | v1 scoped write DTO. |

There is no v2 `session.open` or `session.close`; unknown methods return `unsupported_operation`. The remaining v1 domain errors still apply. Read replies are point-in-time results, not ongoing ownership or completion evidence. `session.active` lists only daemon lease-held sessions in phases `idle`, `running`, `persisting`, `cleaning`; `turn_id` is null for idle. Disk-only sessions are found via `session.list`.

## Admission, control and writer state machine

One session actor serializes claim, revoke, turn admission, Stop, snapshot capture and terminal publication. A daemon admission gate serializes connection closure, operation reservations and shutdown with these actor actions; no check-then-enqueue authority gap. Closing a connection has one linearization point: revoke all its grants, remove its event delivery routes and cancel its uncommitted login. Bytes read before closure are not admission. An operation accepted before that point follows its stated lifetime even if its reply is lost; later queued requests fail fencing without effects. Old connection callbacks cannot cancel, detach, publish into, or mutate a new owner's state.

For fresh mutation intents, validate envelope/domain bounds, instance, connection liveness, operation capacity, and required grant **at mutation admission**, then record acceptance and enqueue work atomically. Grant validation checks all of instance, connection, session, token and generation. Stop also checks exact active turn. Rejections do not advance session/control state. At most one active turn per session; unrelated sessions do not wait for another session's provider work. Actor locks are not held while doing provider I/O or disk cleanup.

| State/event | Next state and result |
| --- | --- |
| No actor + claim | Acquire writer lease, load bounded state, create idle actor and grant; conflicting external writer → `session_busy`, no grant. |
| Uncontrolled actor + claim | Preserve turn/lease; allocate fresh generation/token, capture snapshot and subscribe atomically. |
| Controlled actor + claim (even same connection) | `session_controlled`; no takeover or token rotation. |
| Controlled idle + start | Record operation/turn admission, capture per-turn settings, persist user before provider work; running. |
| Controlled running + start | `session_busy`; never a second turn. |
| Running + Stop | Signal cancellation once, remain running until worker completion; repeated distinct Stops may acknowledge while still running. |
| Persisting/cleaning/idle + Stop | `unknown_turn`; terminal outcome may already be settling. Never cancel another turn. |
| Controlled + detach/disconnect | Revoke generation; uncontrolled; running work continues. |
| Running + worker exit | Persisting; freeze accepted text, close activity admission, persist terminal state. |
| Persisting + write success/failure | Cleaning; record persistence result, drain worker resources before terminal publication. |
| Cleaning + cleanup complete | Publish terminal and operation settlement atomically; idle if controlled, otherwise release lease and remove actor. |
| Controlled idle + detach/disconnect | Release lease and remove actor immediately. |
| Claim racing terminal/cleanup | Claim first: snapshot shows active phase and later terminal is delivered. Terminal first: snapshot contains terminal if actor retained; if removed, claim reacquires lease and uses retained latest outcome, or durable replay if expired. |

An uncontrolled cleaning session keeps its lease and can be claimed, but cannot start until idle. Claim failure while loading/sizing rolls back control and any newly acquired lease. A persistence failure settles `failed`, never `completed`; cleanup still precedes release. If a worker cannot stop safely, retain lease/admitted count and report cleaning, not a fabricated successful cleanup. Process termination releases OS lease, but establishes no durable execution guarantee. Normal idle shutdown is allowed only after 60 seconds with zero clients and zero admitted operations (including auth/settings/persistence/cleanup), following a 10-second startup grace; admission and shutdown use the same gate. No idle shutdown while a lease-held actor or worker remains.

## Stable operation outcomes and lost acceptance

Every mutation reserves `(instance_id, operation_id)` in a bounded registry before effects. The immutable intent is method + session ID + semantic payload. Equality is recursive JSON equality with object order ignored, array order preserved, exact strings/types; duplicate JSON keys are rejected. Correlation IDs and control credentials are not part of intent. The registry stores a keyed digest (not auth callback/code/prompt plaintext) to compare intents. This avoids retaining secrets and permits lookup after control changes.

Duplicate handling runs after valid version/instance/connection and syntactic validation, before fresh grant validation: same intent returns `operation_already_known` and executes **nothing**, even if its old grant expired; different intent returns `operation_identity_mismatch`, also no effect. Both direct clients to lookup. It does not re-deliver a grant, auth URL or arbitrary original response. This is not a general retry recommendation: clients must lookup after any uncertain delivery and must never automatically resend a mutation. A new explicit user intent uses a new ID and current grant.

`operation.lookup` uses this exact result shape, all fields required:

```json
{"target_instance_id":"daemon-A","operation_id":"operation-A","state":"accepted","method":"turn.start","session_id":"session-A","result":{"turn_id":"turn-A"},"error":null}
```

| `state` | Meaning; `result` / `error` |
| --- | --- |
| `in_progress` | Reserved and validating under admission; no acceptance decision yet. Both null. Must eventually decide while instance lives. |
| `accepted` | Work admitted, completion unsettled. `result` is `{"turn_id":T}` for turn start, `{"login_id":L}` for login start, otherwise null; error null. |
| `rejected` | Definitively not admitted. Result null; fixed sanitized domain error. |
| `terminal` | Operation finished, not necessarily successful. Result is settlement below; error null on success, fixed sanitized error on failure. |
| `expired` | Tombstone proves identity was seen but result has expired. Method/session/result/error null; no inference about execution. |
| `unknown` | No execution evidence. Method/session/result/error null. This includes every lookup targeting a different instance. |

Known records include required method and nullable session. Terminal turn-start result is `{"turn_id":T,"status":"completed|cancelled|failed","persistence":"committed|failed"}` (the vertical bars describe enum alternatives, not literal values). Text is retrieved only by claim snapshot or durable replay. Terminal login result is `{"login_id":L,"status":"completed|cancelled|failed","cleanup_complete":true}`. All other terminal results are `{"status":"completed|failed"}`, plus required nullable `session_id` for session creation (null if creation failed before a durable ID existed). Completed and cancelled settlements have `error:null`; failed turns use `internal_error` for ordinary runtime failure, `output_limit_exceeded` for rejected oversized output, or `persistence_failed` when persistence failed (takes precedence). Turn event and lookup errors must match. Failed login uses `internal_error`; other failures use their domain error. Admission failures before a turn/login ID exists are rejected, not terminal. Claim settlement never returns the grant: a lost claim reply requires disconnect to revoke it, then a new connection and new explicit claim. Inspect current state, not an old acknowledgement, for detach/cancel/config/auth effects.

Outcomes for synchronous mutations can go directly from reservation to terminal. A turn start stays accepted through persistence and cleanup; a login start stays accepted through login cleanup. Callback acceptance is not login completion. Rejected intents are retained when a registry reservation exists. Malformed, stale-instance/connection, capacity and unknown-operation errors before reservation may be unknown on lookup; errors are never evidence of acceptance.

Full settled outcomes (and the latest bounded terminal snapshot for a session) are retained for 600 seconds after settlement. At that deadline replace outcomes with identity-only tombstones for another 600 seconds, then remove them. At exact deadlines expiry wins. No early eviction, no TTL extension on reads/duplicates, and accepted/in-progress entries never expire. Capacity: 256 total entries including tombstones and unsettled entries; reject new mutation with `operation_capacity` **before effects** when full. Expired duplicates return `operation_expired` regardless of payload. After removal the server cannot recognize reuse; clients must never reuse an operation ID, including after restart. Latest terminal snapshots are keyed to retained turn outcomes and removed with them (at most 256).

A fresh instance has no old registry, grants, turns or live cursors. `unknown` and `expired` mean **uncertain**, not rejected or safe to retry. Reconcile durable conversation/settings/auth status and present uncertainty. Do not promise durable exactly-once, resume tools, or automatically resend prompts across crash. Within the live retention window, identity reservation prevents duplicate effects, not lost outcomes after process death.

## Atomic snapshot and live updates

Claim returns `Snapshot` with all fields required:

```json
{"instance_id":"daemon-A","session_id":"session-A","live_sequence":7,"phase":"running","turn":{"turn_id":"turn-A","operation_id":"operation-A","sequence":4,"assistant_text":"Invented partial answer","activity_dropped":1,"replay_required":false},"terminal":null,"activity_replay_available":false}
```

`turn` is null when idle; otherwise it has exactly the shown known fields, capturing accepted text, last per-turn sequence and accumulated activity drop count. `terminal` is null unless idle with a retained last terminal, in which case it is the full `turn.terminal` payload plus its originating `operation_id`. An idle actor whose last terminal is not retained returns null, never invents a successful result; use durable replay/outcome lookup. `phase` uses the discovery enum. Snapshot omits historical activity. A durable replay cursor is not included: request `session.replay` independently using its v1 cursor/resync contract.

When reacquiring a released lease, return retained terminal text as historical evidence for its identified daemon turn, not as proof it is the latest durable conversation. Another writer may have advanced the session while the lease was released. The client must read durable replay after every idle claim (including a null-terminal snapshot) before presenting the current conversation. An old operation outcome must never override newer durable turns.

Under the session actor, claim records the current live boundary, captures the snapshot and installs the new route in a single action. Queue the claim response before all subsequent events. Every later session event has `live_sequence` greater than that boundary, current recipient generation, and the same instance/connection/session. A completion racing claim is either in the snapshot or after it, never neither. The snapshot replaces local partial text; do not replay `turn.started` to a new controller. Snapshot active-turn identity permits it to consume subsequent deltas/terminal without seeing the original acceptance or started event.

`live_sequence` starts at zero on actor creation and increases for each attempted live session event, including omitted activity; retained actor sequence is carried into a later actor in the same instance while its terminal record exists. After expiry a new actor may restart the counter; the new grant makes old cursors invalid. There is no resume-from-live-cursor request. Per-turn `sequence` still obeys v1 started-zero/strictly-increasing rules. Validate both counters after the snapshot; dropped activity may create gaps. Event IDs must not repeat within the current attachment. Reject stale instance, connection, grant generation, session/turn or duplicate/regressing sequences before updating UI. Old socket callbacks must be discarded against the local connection epoch, not bound to the new connection.

`turn.terminal` retains every required v1 field and adds `persistence:"committed"|"failed"` and `error:null|Error`. It is emitted once to the current controller after persistence and cleanup; disconnected clients receive no delivery guarantee. It replaces displayed text with authoritative `assistant_text`, including accepted partial text for cancelled/failed work. Failed persistence uses `status:"failed"`, `persistence:"failed"`, `error.code:"persistence_failed"`, `replay_required:true`; durable replay may lack that text, so never overwrite the failure with a claim of saved success. The in-memory outcome/snapshot remains available only for the stated retention period. No post-terminal turn events.

Assistant acceptance must satisfy the inherited `max_string_bytes` bound on assembled text and reserve enough encoded space for the **complete active and idle snapshots and terminal**, their payloads and enclosing records, including JSON escaping and worst-case bounded metadata, before accepting each delta into runtime/session state. If the next delta cannot fit, reject that delta, cancel execution and settle failed with the previously accepted text and `output_limit_exceeded`. Never truncate authoritative text. Snapshot serialization must not become an after-the-fact failure that prevents attaching to an already accepted turn.

Best-effort activity may be dropped while disconnected or on bounded queue overflow, consuming both counters and incrementing `activity_dropped`. All non-activity live events are ordered, never silently dropped on a still-trusted connection. If their delivery cannot fit, disconnect that slow client and revoke control; the turn still continues and is recovered by snapshot. Gaps are progress loss, not durable activity history. On reconnect discard all old live state, initialize/preflight, inspect active sessions and operation outcome, explicitly claim, replace with snapshot, then read durable replay when `replay_required` is true. A terminal snapshot plus a later durable replay is reconciliation, not a second terminal notification.

## Every operation's disconnect lifetime

| Operation group | After admission before disconnect | Safe reconciliation if reply lost |
| --- | --- | --- |
| Initialize/status/capabilities/active/list/replay/auth.status/catalog.providers/catalog.models/config.get/lookup | Connection-only bounded reads may be discarded/cancelled. No execution promise. | Repeat reads on initialized new connection; cursors follow v1 resync rules. |
| session.create | Finish durable creation and release temporary writer resources. | Lookup returned session ID; unknown → list/reconcile, never auto-create again. |
| session.claim | Grant exists until disconnect linearization, then revoked. | New explicit claim after reconnect; old result cannot restore authority. |
| session.detach | Complete revocation/idle release. | Discover and explicitly claim if desired. |
| turn.start | Continue through execution, persistence, cleanup. | Lookup + discover + claim; never autoresend. |
| turn.cancel | Accepted cancellation signal remains; completion may win the race. | Snapshot/lookup; Stop acknowledgement is not terminal. |
| auth.login.start/callback/cancel | Only initiating connection may act. Disconnect cancels initiating LOGIN and cleans callback listener, exchange worker and ephemeral material. Callback operation alone does not make the exchange committed. | Lookup start outcome and auth.status. Never resend callback/code or reopen login automatically. |
| auth.logout | Accepted locked auth mutation finishes. | auth.status; unknown does not authorize blind retry. |
| config.set | Accepted validation/persistence finishes with shared locks. | Reread config.get effective **and** saved state; lookup alone is not current settings. No blind retry. |
| catalog.refresh | Accepted bounded discovery/cache update completes; disconnected delivery is discarded. | Read catalogs/status; only explicit user action starts another refresh. |

Login cancellation versus commit is serialized under the shared provider auth lock and provider generation: if protected credential replacement commits first, completed login may win despite disconnect; if cancellation/revocation wins first, no late exchange may commit. Cleanup completes in either case before terminal settlement. Logout generation continues to fence a pending login. No credentials, URLs, callback codes or account identities enter discovery, outcomes, fixtures or persistent session logs. Transient v1 login progress is sent only to its initiating connection, not to a new controller.

For lookup, map v1 login terminal `state:"exchange_succeeded"` to `status:"completed"`, `state:"cancelled"` to `status:"cancelled"`, and all six documented failure states to `status:"failed"` with the fixed `internal_error`. Keep the original bounded state in the live auth terminal payload. Callback/cancel targeting another connection's login returns `unknown_login` without effects.

Auth and config keep existing cross-process locks, permissions, atomic writes, redaction and scoped roots. Startup environment/provider definitions, instructions and skills remain fixed for the daemon. Per-turn selection/reasoning/fast settings are reloaded and captured at turn admission under the shared config lock; a config commit ordered before that capture affects the turn, one ordered after does not. A failed settings read rejects admission. The provider worker uses this capture without reloading. Status/config.get reread effective state; auth retains startup provider definitions. Settings writes do not silently rebuild startup resources and no config push event exists.

## Bounds, capacity and failure policy

All v1 general limits and activity bounds remain required with their documented values/units, except `max_session_attachments:16` now bounds daemon lease-held actors (including uncontrolled cleanup). The following additional required `limits` keys are fixed for this v2 design. Record/payload bounds apply recursively even to unknown output members; consumers validate independent local caps before negotiation. No unbounded input/worker/event queue.

| Limit | Value | Unit/scope |
| --- | ---: | --- |
| `max_connections` | 16 | Initialized + pending connections per daemon; excess sockets close before handshake. |
| `handshake_timeout_ms` | 5000 | Accept to successful initialize; close on deadline, no mutations. |
| `max_inflight_requests` | 32 | Per connection, reserved through response write. |
| `request_timeout_ms` | 30000 | Complete record through admission decision/read reply; timeout before admission → `request_timeout`; admitted mutations continue. |
| `max_active_turns` | 16 | Per daemon, includes persistence/cleanup. |
| `max_operation_entries` | 256 | Includes all outcomes/tombstones, as above. |
| `operation_retention_ms` | 600000 | Settled full result retention. |
| `operation_tombstone_ms` | 600000 | Additional tombstone retention. |
| `max_snapshot_bytes` | 24576 | Compact encoded Snapshot; claim response must also fit 32768-byte payload. |
| `max_queued_records` | 64 | Per connection outbound queue. |
| `max_queued_bytes` | 262144 | Per connection outbound encoded bytes; whichever queue cap comes first. |
| `write_timeout_ms` | 5000 | One pending socket write with no forward progress; close/revoke, not cancel turns. |
| `max_auth_operations` | 1 | Daemon login including cleanup; shared store lock still cross-process. |
| `max_config_operations` | 1 | Daemon config/catalog worker including cleanup. |
| `idle_shutdown_ms` | 60000 | Zero-client/zero-operation idle duration. |
| `startup_grace_ms` | 10000 | Minimum lifetime after readiness. |

Use monotonic time for deadlines, not client clocks. Partial input obeys record bound and a 30-second no-progress deadline even after handshake; disconnect on timeout. Full output queue drops only activity; otherwise close the client. Admissions exceeding request/actor/worker bounds fail with `limit_exceeded`, `session_busy`, `too_many_active_turns`, `auth_busy` or `configuration_busy` as applicable; no waiter registry outside these caps. A running turn has the existing runtime cancellation/provider/tool time bounds, not a new arbitrary whole-turn deadline. A worker that still owns resources counts against shutdown/capacity until safe cleanup; pressure never releases its writer lease.

Additional v2 error codes have fixed messages: `stale_instance` ("Daemon instance changed."), `stale_connection` ("Connection is no longer valid."), `stale_grant` ("Control is no longer valid."), `session_controlled` ("Session already has a controller."), `operation_identity_mismatch` ("Operation identity has different intent."), `operation_already_known` ("Look up the existing operation."), `operation_expired` ("Operation outcome expired."), `operation_capacity` ("Operation registry is full."), `already_initialized` ("Connection is already initialized."), `request_timeout` ("Request was not admitted before timeout."), `persistence_failed` ("Terminal state could not be saved."), `output_limit_exceeded` ("Assistant output exceeded the negotiated bound."). Existing domain errors use v1 shapes and fixed sanitized messages. Unknown errors are failures, never retry instructions.

## Verification and independent consumer handoff

[Versioned synthetic vectors](../../tests/fixtures/application_service/persistent_v2/README.md) cover the race and uncertainty rules. They are specification examples/consumer expectations, **not a server implementation or runtime test suite**. Follow #497's bounded extension and complete-event preflight rules. Preserve the existing schema-1 v1 fixture suite and Companion [#11](https://github.com/magimetal/magi-companion/issues/11)/[PR #14](https://github.com/magimetal/magi-companion/pull/14) baseline; new v2 cases do not relax it or prove Swift compatibility.

Backend #502 owns coordinator admission/leases/outcomes, #503 transport/startup, #504 Mission Control exclusion, and #505 real macOS/Linux races and resource gates. The in-process core and its synthetic lifecycle tests are described in [persistent service core](../features/persistent-service-core.md). Companion #12 must implement production DTO/preflight/reconnect paths using these names and vectors, then separately verify helper packaging. No live provider, private store, OS survival or signed-helper verification is claimed by publishing this RFC.
