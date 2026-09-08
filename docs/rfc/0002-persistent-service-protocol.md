# RFC-0002: Persistent application-service protocol

Status: **In-process coordinator and private Unix adapter implemented; platform release gates pending.** Wire version: **2**. See the [core boundary](../features/persistent-service-core.md), [Unix launch contract](../features/unix-daemon.md), and [release evidence](../features/persistent-backend-readiness.md). Tracks [#501](https://github.com/magimetal/magi-code/issues/501), [#502](https://github.com/magimetal/magi-code/issues/502), [#503](https://github.com/magimetal/magi-code/issues/503), and [#505](https://github.com/magimetal/magi-code/issues/505). Parent: [#500](https://github.com/magimetal/magi-code/issues/500).

**Forward update — #556:** wire v1 stdio is retired by explicit owner decision, without backwards compatibility. This RFC now specifies the sole service wire contract, together with the self-contained [v2 domain schemas, decoding rules, errors and general limits](../features/application-service.md). Original dual-interface assumptions are historical, not supported behavior. Companion [#25](https://github.com/magimetal/magi-companion/issues/25) must be verified with the backend artifact before shipping a v1-removing helper pin; this update does not verify that coordination.

## Scope and version boundary

This is the normative lifecycle/envelope contract for the persistent service in the existing binary. Only wire **2** on private Unix sockets (`unix`) is supported, on macOS and Linux. No Windows service transport is added. The transport-independent core advertises no transport. There is no stdio service, fallback or reinterpretation of v1 initialization. Explicit wire validation remains separate from exact package matching in Unix discovery/handshake and from fixture/profile schema versions.

The same binary/runtime own execution. No reboot/logout/crash continuation, automatic resend of uncertain mutations, durable activity replay, live viewers, simultaneous controllers, approvals, steering, root service, remote TCP or live Mission Control takeover. The separately negotiated [application resources profile](../features/application-resources.md) extends the ordinary profile with tools/skills; it does not restore wire v1. Launch/security rules are in the [Unix contract](../features/unix-daemon.md).

The [application-service v2 domain contract](../features/application-service.md) defines required DTOs for auth, catalogs/configuration, durable session list/replay, activity, terminal events, general errors and bounds. This RFC defines connection lifetime, reservations, control, envelopes and outcomes. Requests remain strict; bounded unknown output members are permitted, but unknown semantic enums/events are not optional extensions.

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
| `live_sequence` | Session-wide integer ordering of live transitions; independent of per-turn `sequence` and durable replay cursors. |

A canonical workspace singleton is not workspace execution exclusion. Distinct sessions may run concurrently, including standalone CLI sessions. The authoritative cross-process filesystem writer lease is keyed by resolved state root + durable session, shared by daemon and Mission Control. A control grant is frontend authority, not that lease. Only the holder writes. Mission Control reports busy instead of attaching as a live writer. No lock stealing, alternate version singleton, busy restart or upgrade.

## Wire envelopes and initialization

Use bounded UTF-8 JSONL framing on the authenticated socket. Each ordinary request has exactly these fields; nullable slots are required:

```json
{"protocol_version":2,"kind":"request","request_id":"r1","instance_id":"daemon-A","connection_id":"connection-A","session_id":"session-A","operation_id":"operation-A","control":{"grant_id":"grant-A","generation":1},"method":"turn.start","payload":{"prompt":"Invented question"}}
```

`control` is either the shown object or null. Read-only operations use `operation_id:null`; every mutation requires a nonnull operation ID. `session_id` and `control` are nonnull only where the operation table requires them. Request method/payload fields are strict. Integers are JSON integers in 0..9007199254740991, never booleans; generations start at 1. Exhaustion refuses new work with `limit_exceeded`, never wraps.

A response echoes request identities except `control` (never echo a grant), with `kind:"response"`, `method`, `payload` and `error`. Success requires valid correlation, a method-valid payload and `error:null`; failure has `payload:null` and `error:{"code":"stale_grant","message":"Control is no longer valid."}`. Unsafe/unextractable correlation fields are null. Response instance/connection identify the serving daemon/socket even on stale-identity errors; validate them before applying results.

All shown response slots are required, including nullable ones; `protocol_version` is always 2, also on unsupported-version errors:

```json
{"protocol_version":2,"kind":"response","instance_id":"daemon-A","connection_id":"connection-A","request_id":"r1","session_id":"session-A","operation_id":"operation-A","method":"turn.start","payload":{"turn_id":"turn-A","status":"accepted"},"error":null}
```

An event has `protocol_version`, `kind:"event"`, `instance_id`, `connection_id`, `event_id`, `session_id`, `operation_id`, `grant_generation`, `live_sequence`, `event`, and `payload`. No `request_id`: a later connection need not know the initiating request. Session events use the **recipient's current** grant generation; operation ID identifies the originating turn mutation. Auth events use null session, grant generation and live sequence, and the initiating login's operation ID. The existing six event names and domain payloads are retained: `turn.started`, `turn.assistant_delta`, `turn.activity`, `turn.terminal`, `auth.login.progress`, `auth.login.terminal`. No implicit subscriptions.

```json
{"protocol_version":2,"kind":"event","instance_id":"daemon-A","connection_id":"connection-A","event_id":"event-A","session_id":"session-A","operation_id":"operation-A","grant_generation":1,"live_sequence":2,"event":"turn.assistant_delta","payload":{"turn_id":"turn-A","sequence":1,"text":"Invented answer"}}
```

First request must be `initialize`, with instance, connection, session, operation and control all null, and payload `{"supported_protocol_versions":[2],"requested_capabilities":[]}`. Response payload contains:

- `protocol_version:2`, `server_name:"magi-code"`, `server_version` (package string);
- `instance_id`, `connection_id`, `workspace_id`, `state_root_id`;
- `limits` and `capabilities` with `limits`, `protocol_versions:[2]`, `transports:["unix"]`, the complete ordinary operation/event sets below and the [activity object](../features/application-service.md#activity-capabilities), including unsupported flags false. Required limit keys must exist and agree in both maps. Bounded added keys may appear in either map; values must agree when a key appears in both. Consumers retain independent allocation bounds.

Envelope identities match the payload's fresh instance/connection. Unsupported version/capability and malformed input use the [domain errors](../features/application-service.md#errors-and-validation) without admission. Initialize once per connection; a second attempt returns `already_initialized`. Other routes require initialization. Before any mutation, validate the successful response, transport, expected workspace/state root, version, required operations, **entire event set**, activity flags and required bounds against independent local limits. Unknown events or unsafe output bounds mean local incompatibility and zero mutations. No pipelined mutation before preflight. Never restart or bypass an incompatible busy daemon.

## Operation catalogue

These 22 names form the complete ordinary v2 operation set. `{}` means an empty object. Domain DTOs below refer only to the [current v2 domain contract](../features/application-service.md). Every read requires null operation/control. Every mutation requires an operation ID. `S` means required envelope session, `G` required current control; other session/control slots must be null. The optional application resources profile adds its separately documented operations/events.

| Method | Access | Request payload → success payload |
| --- | --- | --- |
| `initialize` | handshake | As above. |
| `status` | read | `{}` → `service:"ready"`, `provider_auth_ready`, `instance_id`, `workspace_id`, `state_root_id`, `connected_clients`, `admitted_operations` (includes cleanup). |
| `capabilities` | read | `{}` → initialization's complete capability object. |
| `session.list` | read | [Durable list request/result](../features/application-service.md#sessions), not live ownership evidence. |
| `session.create` | mutation | `{}` → `{"session_id":S}`. Creates durably but does not claim. |
| `session.active` | read | `{}` → `{"sessions":[{"session_id":S,"controlled":true,"phase":"running","turn_id":T}]}`. Entire bounded live registry, sorted by session ID; no paging, text, owners or grants. |
| `session.claim` | mutation, S | `{}` → `{"grant_id":G,"generation":N,"snapshot":Snapshot}`. Acquires control and atomically attaches; no separate open/attach/viewer operation. |
| `session.detach` | mutation, S G | `{}` → `{"status":"detached"}`. Revokes control, never cancels. |
| `session.replay` | read, S | [Replay request/result](../features/application-service.md#durable-replay). Durable conversation only; allowed without control, with busy/bounds protection. Never live activity. |
| `turn.start` | mutation, S G | `{"prompt":string}` → `{"turn_id":T,"status":"accepted"}`. No implicit session creation. |
| `turn.cancel` | mutation, S G | `{"turn_id":T}` → `{"turn_id":T,"session_id":S,"status":"cancellation_requested"}`. Explicit UI **Stop** only; never infer from disconnect/detach. |
| `operation.lookup` | read | `{"target_instance_id":I,"operation_id":O}` → Outcome below. |
| `auth.status` | read | [Auth DTOs](../features/application-service.md#authentication). |
| `auth.login.start` | mutation | Auth DTOs. |
| `auth.login.callback` | mutation | Auth DTOs; login must belong to this connection. |
| `auth.login.cancel` | mutation | Auth DTOs; login must belong to this connection. |
| `auth.logout` | mutation | Auth DTOs. |
| `catalog.providers` | read | [Catalog DTOs](../features/application-service.md#provider-and-model-catalogs). |
| `catalog.models` | read | Catalog DTOs. |
| `catalog.refresh` | mutation | Catalog DTOs. |
| `config.get` | read | [Effective/saved settings DTO](../features/application-service.md#read-effective-settings). |
| `config.set` | mutation | [Scoped write DTO](../features/application-service.md#persist-a-scoped-change). |

There is no `session.open` or `session.close`; unknown methods return `unsupported_operation`. Domain errors apply unchanged. Read replies are point-in-time results, not ownership/completion evidence. `session.active` lists only daemon lease-held sessions in phases `idle`, `running`, `persisting`, `cleaning`; turn ID is null for idle. Disk-only sessions use `session.list`.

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

`turn` is null when idle; otherwise it contains the shown known fields capturing accepted text, last per-turn sequence and activity drop count. `terminal` is null unless idle with a retained last terminal, then it is the complete terminal payload plus originating `operation_id`. If no terminal is retained, use durable replay/outcome lookup, never invent success. Phase uses the discovery enum. No historical activity or durable replay cursor is included; request replay using its [cursor/resync contract](../features/application-service.md#durable-replay).

When reacquiring a released lease, return retained terminal text as historical evidence for its identified daemon turn, not as proof it is the latest durable conversation. Another writer may have advanced the session while the lease was released. The client must read durable replay after every idle claim (including a null-terminal snapshot) before presenting the current conversation. An old operation outcome must never override newer durable turns.

Under the session actor, claim records the current live boundary, captures the snapshot and installs the new route in a single action. Queue the claim response before all subsequent events. Every later session event has `live_sequence` greater than that boundary, current recipient generation, and the same instance/connection/session. A completion racing claim is either in the snapshot or after it, never neither. The snapshot replaces local partial text; do not replay `turn.started` to a new controller. Snapshot active-turn identity permits it to consume subsequent deltas/terminal without seeing the original acceptance or started event.

`live_sequence` starts at zero on actor creation and increases for attempted live session events, including omitted activity; retained actor sequence carries into later actors while their terminal record exists. After expiry a new actor may restart the counter; the new grant invalidates old cursors. There is no live-cursor resume request. Per-turn sequence starts at zero and strictly increases, with gaps for dropped activity. Validate both counters after snapshot. Event IDs cannot repeat within an attachment. Reject stale instance/connection/grant/session/turn or regressing sequences before updating UI. Discard old socket callbacks against the local connection epoch.

The complete [terminal DTO](../features/application-service.md#turn-completion-and-ordering) includes required `persistence:"committed"|"failed"` and `error:null|Error`. Emit once to the current controller after persistence and cleanup; disconnected clients have no delivery guarantee. Replace displayed text with authoritative `assistant_text`, including partial cancelled/failed output. Failed persistence uses failed status, failed persistence, `persistence_failed` and replay required; durable replay may lack that text. In-memory outcome/snapshot exists only for its retention window. No post-terminal events.

Assistant acceptance must satisfy the inherited `max_string_bytes` bound on assembled text and reserve enough encoded space for the **complete active and idle snapshots and terminal**, their payloads and enclosing records, including JSON escaping and worst-case bounded metadata, before accepting each delta into runtime/session state. If the next delta cannot fit, reject that delta, cancel execution and settle failed with the previously accepted text and `output_limit_exceeded`. Never truncate authoritative text. Snapshot serialization must not become an after-the-fact failure that prevents attaching to an already accepted turn.

Best-effort activity may be dropped while disconnected or on bounded queue overflow, consuming both counters and incrementing `activity_dropped`. All non-activity live events are ordered, never silently dropped on a still-trusted connection. If their delivery cannot fit, disconnect that slow client and revoke control; the turn still continues and is recovered by snapshot. Gaps are progress loss, not durable activity history. On reconnect discard all old live state, initialize/preflight, inspect active sessions and operation outcome, explicitly claim, replace with snapshot, then read durable replay when `replay_required` is true. A terminal snapshot plus a later durable replay is reconciliation, not a second terminal notification.

## Every operation's disconnect lifetime

| Operation group | After admission before disconnect | Safe reconciliation if reply lost |
| --- | --- | --- |
| Initialize/status/capabilities/active/list/replay/auth.status/catalog.providers/catalog.models/config.get/lookup | Connection-only bounded reads may be discarded/cancelled. No execution promise. | Repeat reads on initialized new connection; durable cursors follow the replay resync rules. |
| session.create | Finish durable creation and release temporary writer resources. | Lookup returned session ID; unknown → list/reconcile, never auto-create again. |
| session.claim | Grant exists until disconnect linearization, then revoked. | New explicit claim after reconnect; old result cannot restore authority. |
| session.detach | Complete revocation/idle release. | Discover and explicitly claim if desired. |
| turn.start | Continue through execution, persistence, cleanup. | Lookup + discover + claim; never autoresend. |
| turn.cancel | Accepted cancellation signal remains; completion may win the race. | Snapshot/lookup; Stop acknowledgement is not terminal. |
| auth.login.start/callback/cancel | Only initiating connection may act. Disconnect cancels initiating LOGIN and cleans callback listener, exchange worker and ephemeral material. Callback operation alone does not make the exchange committed. | Lookup start outcome and auth.status. Never resend callback/code or reopen login automatically. |
| auth.logout | Accepted locked auth mutation finishes. | auth.status; unknown does not authorize blind retry. |
| config.set | Accepted validation/persistence finishes with shared locks. | Reread config.get effective **and** saved state; lookup alone is not current settings. No blind retry. |
| catalog.refresh | Accepted bounded discovery/cache update completes; disconnected delivery is discarded. | Read catalogs/status; only explicit user action starts another refresh. |

Login cancellation versus commit is serialized under shared provider auth lock/generation: protected credential replacement may win despite disconnect; cancellation/revocation winning first prevents late commit. Cleanup precedes settlement. Logout generation fences pending login. No credentials, auth URLs/codes or account identities enter discovery, outcomes, fixtures or durable session logs. Transient login progress goes only to its initiating connection.

For lookup, map login terminal `exchange_succeeded` to completed, `cancelled` to cancelled, and the six [documented failure states](../features/application-service.md#codex-login) to failed with fixed `internal_error`. Keep the original state in live auth payloads. Callback/cancel for another connection's login returns `unknown_login` without effects.

Auth and config keep existing cross-process locks, permissions, atomic writes, redaction and scoped roots. Startup environment/provider definitions, instructions and skills remain fixed for the daemon. Per-turn selection/reasoning/fast settings are reloaded and captured at turn admission under the shared config lock; a config commit ordered before that capture affects the turn, one ordered after does not. A failed settings read rejects admission. The provider worker uses this capture without reloading. Status/config.get reread effective state; auth retains startup provider definitions. Settings writes do not silently rebuild startup resources and no config push event exists.

## Bounds, capacity and failure policy

All [general limits and activity bounds](../features/application-service.md#advertised-limits) are required, including `max_session_attachments:16` for daemon lease-held actors and uncontrolled cleanup. Additional required limits follow. Apply record/payload bounds recursively even to unknown output members; validate independent local allocation caps before negotiation. No unbounded queue.

| Limit | Value | Unit/scope |
| --- | ---: | --- |
| `max_connections` | 16 | Initialized + pending persistent core connections; the Unix adapter separately caps sockets, including initial identity handshakes, at 32. |
| `handshake_timeout_ms` | 5000 | Core connection registration to successful initialize; the preceding Unix identity handshake has its own five-second deadline. |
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

Use monotonic deadlines. The Unix adapter closes oversized frames and incomplete frames after five seconds from frame start, including after initialization; the 30-second request timeout applies to complete submitted records, not partial input. Full output queues drop only activity; otherwise close the client. Admission pressure returns `limit_exceeded`, `session_busy`, `too_many_active_turns`, `auth_busy` or `configuration_busy` as applicable. There is no whole-turn deadline beyond runtime provider/tool/cancellation bounds. Resources still owned by a worker count against shutdown/capacity until cleanup; pressure never releases its writer lease.

Additional error codes have fixed messages: `stale_instance` ("Daemon instance changed."), `stale_connection` ("Connection is no longer valid."), `stale_grant` ("Control is no longer valid."), `session_controlled` ("Session already has a controller."), `operation_identity_mismatch` ("Operation identity has different intent."), `operation_already_known` ("Look up the existing operation."), `operation_expired` ("Operation outcome expired."), `operation_capacity` ("Operation registry is full."), `already_initialized` ("Connection is already initialized."), `request_timeout` ("Request was not admitted before timeout."), `persistence_failed` ("Terminal state could not be saved."), `output_limit_exceeded` ("Assistant output exceeded the negotiated bound."). All use required string `code`/`message` under the general error bounds. Unknown codes remain failures, never retry instructions.

## Verification and independent consumer handoff

[Versioned synthetic vectors](../../tests/fixtures/application_service/persistent_v2/README.md) cover race/uncertainty rules, not server execution or Swift compatibility. Preserve bounded extension, full-event preflight, correlation/reservation, first-rejection and end-of-trace assertions when migrating historical schema-1 v1 traces. Historical Companion #11 provenance is not a normative v2 fixture contract.

The [release evidence matrix](../features/persistent-backend-readiness.md) separates synthetic checks, actual backend-process tests, platform/security evidence, signed artifacts and authorized live checks. Companion #25 may migrate against existing v2 before backend retirement merges. After merge, adopt a tested artifact and synchronize packaging/helper revision; ship only after both sides are verified together, with explicit digest staging/selection and unchanged safe daemon admission/idle stop. No frontend, signed-helper or live-provider verification is claimed here.
