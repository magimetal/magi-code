# Local-agent stdio protocol

## Invocation and implementation status

`magi-code serve --stdio` serves **magi-code.local-agent**, version **1**, on inherited stdin/stdout pipes. This is a new contract, incompatible with retired application-service v1/v2 profiles. No embedding API, daemon, sockets or second binary.

Implemented: `initialize`, `status`, `shutdown`. Only these capabilities are advertised. Reserved operations below are unavailable until #821–#823 land; clients must not infer agent readiness from a successful handshake. B1 performs no settings/auth reads, migration, directory creation, session work, provider requests, MCP startup or terminal initialization. Effective provider/model are `null`, readiness is `runtime_unavailable`. Shared startup/network/MCP policy belongs to #821; configured readiness must be established there before mutation capabilities become available.

Initial transport supports Unix pipes (macOS/Linux); Windows `serve` fails explicitly, without changing normal CLI support. TTYs, regular files and sockets are not supported transport endpoints. Other launch flags cannot accompany `serve`; existing default/`--prompt` TTY requirements and legacy `--app`/`daemon` rejections remain unchanged.

Ma-gi supplies cwd `~/.ma-gi/agent` and owns one child for its lifetime. Backend resolves normal `MC_HOME` (default `~/.magi-code`), without copying credentials or changing settings. Backend owns history; client owns drafts/UI and a selected **durable** session ID. Backend tools are not an OS sandbox. Never fall back to frontend provider/tool execution.

## Frames, correlation and compatibility

UTF-8 JSON objects, one per LF-terminated line. No banner, ANSI styling, raw JSONL, internal event serialization or raw chain-of-thought. CR before LF counts toward byte limits and is JSON whitespace. Empty lines are invalid. EOF without LF does not execute a partial request. Each request contains exactly these fields (unknown/duplicate top-level fields rejected):

```json
{"protocol":"magi-code.local-agent","version":1,"id":"r1","method":"initialize","params":{"required_capabilities":["status","shutdown"]}}
```

Examples here are **synthetic**, not provider/native frontend traces. Every response contains `protocol`, `version`, `type="response"`, `instance_id`, `seq`, `id`, and exactly one of `result` or `error`. `error` is `{ "code": "..." }`, never submitted text or underlying exceptions. Invalid/unrecoverable request identity uses `id=null`; otherwise `id` equals request ID. Responses follow input order in B1; clients must correlate by ID, not order. Sequence numbers start at 1, strictly increase across **all** output frames, and reset with a new child. Partial output lines are not usable messages.

Every child has a fresh UUID `instance_id`; scope all ephemeral identifiers to it. Context identity is an opaque SHA-256 digest of resolved canonical cwd and resolved storage-root paths, captured once. It does not disclose those paths, assert permissions, hash settings, or provide a security boundary. B1 does not follow/create a missing storage root. Restart required for external settings changes in this milestone; later runtime credential refresh remains normal.

Request IDs and method/capability names: 1–64 ASCII bytes from `[A-Za-z0-9._-]`. Request IDs **must never be reused within a child**, even after response. Backend retains at most 4096 IDs (including rejected well-formed requests); the next new ID gets `request_limit` and closes. Duplicate IDs get `duplicate_id` and never reexecute work. This stronger lifetime rule also prevents duplicate live requests. Clients retain their own bounds and never replay uncertain accepted requests after disconnect.

Protocol/version mismatch emits `protocol_mismatch`, then closes. Clients must fail closed on unknown protocol/version, frame type, error code, event name or enum semantics; unknown additional result fields may be ignored. Required capability negotiation, not version alone, admits future functionality. Adding optional fields/capabilities can retain version 1; changing required fields, meanings or limits incompatibly requires a new version. Do not implement reserved operations by accepting private Rust DTOs.

## Implemented operations

- `initialize`: params exactly `{ "required_capabilities": [string, ...] }`, at most 16 names. Unsupported required capability → `unsupported_capability`; no initialization occurs. Successful result contains `capabilities`, `limits`, `status`. Repeating successful initialization → `already_initialized`.
- `status`: params exactly `{}`; requires initialization. Result `{ "state":"idle", "readiness":"runtime_unavailable", "provider":null, "model":null, "context_id":"<digest>", "session_id":null, "run_id":null }`. Never performs a provider request.
- `shutdown`: params exactly `{}`; allowed before initialization. Result `{ "state":"stopping" }`; no later input admitted. Drain output within deadlines and exit.

Initialization result `limits` publishes the concrete bounds below. Provider/model become safe effective names only after shared startup lands; never return tokens, headers, credential paths/files or raw provider responses. Future readiness values reserved: `ready`, `provider_unavailable`, `profile_invalid`, `mcp_unavailable`. Startup errors must not open auth UI; configure login/settings through normal magi-code.

## Bounds and failure policy

| Bound | Version 1 value |
| --- | --- |
| Input frame | 65,536 bytes excluding LF |
| Output frame | 65,536 bytes including LF |
| JSON nesting | 32 containers; serde recursion guard also retained |
| ID/method/capability | 64 ASCII bytes |
| Prompt (reserved) | 16,384 UTF-8 bytes, non-whitespace |
| Content chunk (reserved) | 16,384 UTF-8 bytes |
| History page (reserved) | 32,768 serialized UTF-8 bytes, at most 100 entries |
| Pending output | 32 frames, each at most one output frame |
| Request IDs per child | 4096 |
| Output deadline | 2000 ms from enqueue, **not** reset by partial progress |

One partial input frame, one 4096-byte read batch and at most 32 output frames are buffered. Each parse is limited by frame size/depth. B1 admits synchronous operations with at most 32 pending responses; caller must bound in-flight requests independently. Reading remains enabled when output stalls; one nonblocking ordered writer handles all protocol bytes. Queue overflow terminates immediately with exit 1: no silent authoritative drop. The oldest output frame exceeding its absolute deadline terminates with exit 1. Partial writes cannot postpone this deadline. Broken output terminates with exit 1. EOF stops admission and drains pending output under existing deadlines, then exits 0; an unterminated frame gets `incomplete_frame` if deliverable. Oversize detection happens on byte 65,537, emits `frame_too_large`, then closes without unbounded draining. Idle clients have no input deadline, but cannot exceed one partial-frame buffer.

No worker exists in B1. When workers land, EOF, output failure/overflow/deadline and explicit shutdown cancel through existing cancellation; deny pending approvals, stop admission and bound cleanup to 2000 ms before process exit. Output delivery after connection loss is never guaranteed. No uncertain work is auto-replayed. Message display completion, worker cleanup and durable history are distinct.

B1 errors: `invalid_frame` (depth/framing structure), `invalid_request` (JSON/UTF-8/envelope/identity), `invalid_params`, `protocol_mismatch`, `unsupported_method`, `unsupported_capability`, `not_initialized`, `already_initialized`, `duplicate_id`, `request_limit`, `frame_too_large`, `incomplete_frame`. All nonfatal errors leave the connection usable; mismatch/request-limit/oversize close as specified. Errors do not echo untrusted input. Runtime transport failure exits 1 without stderr diagnostics: even a fixed diagnostic could block cleanup on a full stderr pipe. Stdout contains protocol bytes only. Invalid launch exits 2 before runtime side effects. An error response does not imply failed execution of a previously admitted request with the same ID.

## Reserved session and history contract (#822)

**Not advertised or executable in B1.** Each response/event retains the envelope above; future events use `type="event"`, `event`, `data`, no request `id`. Commands require successful initialization and advertised capability. Unknown operations currently return `unsupported_method` without session/tool effects.

- `session.create`, params `{}`: result `{ "session_id":string, "durable":false, "revision":string }`. Allocate one attached lazy handle; no placeholder history. Same-child `session.open` may reopen that handle before persistence. First required input append makes it durable. Client saves relaunch ID only after `input.persisted`; if child dies earlier, explicitly create again.
- `session.open`, params `{ "session_id":string }`: exact ID only; result `{ "session_id":string, "durable":boolean, "revision":string, "notices":[string] }`. Never most-recent/new-session fallback. Restore validated saved preferences with safe notices. Reject busy attachment while run/relevant cleanup owns resources. Writer/active leases survive all worker/title cleanup, then release.
- `history.page`, params `{ "session_id":string, "revision":string, "cursor":string|null }`: result `{ "session_id":string, "revision":string, "entries":[entry], "next_cursor":string|null, "complete":boolean }`. Start at null cursor. Revision denotes immutable bounded projection; stale snapshot/cursor → `stale_revision`. Page order is chronological. `complete=true` only on last page of a complete projection. No silent truncation; oversized single entry uses content chunks below or `content_limit`. Snapshot budget: 8 MiB serialized projection, at most 10,000 entries; exceeding it → `history_limit`, not a fake complete page. Cursor max 64 ASCII bytes.

Each entry: `{ "message_id":string, "kind":"user"|"assistant"|"reasoning_summary"|"activity"|"compaction"|"diagnostic", "text":string, "partial":boolean, "part":integer, "last_part":boolean }`. IDs scope to session + revision, not forever across compaction/history replacement. Part starts at 0; concatenate contiguous parts of the same entry only. Each text part respects content-chunk bounds. Project one reconciled assistant copy, never both stored chunks and complete output. Exclude internal automatic/provider-only prompts and raw reasoning; only permitted summaries. Sanitize/redact all projections. Provider replay remains backend-owned and distinct from presentation.

All reserved text chunks must fit both raw UTF-8 and serialized frame/page bounds; JSON escaping may require smaller parts. Revision, cursor, message and activity IDs are opaque strings following the 64-byte ID grammar. Keep one history snapshot per attachment; mutations invalidate its revision. `session.create`/`session.open` replace the attachment only while idle, releasing previous ownership after cleanup; active work rejects `busy` without implicit cancellation.

Session IDs are existing durable backend IDs, at most 64 ASCII bytes. Reject missing (`session_missing`), owned (`session_busy`), unsafe/unreadable/malformed (`session_invalid`), over-budget (`history_limit`) or wrong-workspace (`cwd_mismatch`) sessions explicitly. Fixed-workspace resume compares canonical recorded cwd with canonical child cwd; missing recorded path fails `cwd_mismatch`; absent older metadata yields `cwd_unverified` notice, never fabricated verification. Attachment must not raise stored delegation limits. Normal retention applies (30-day default), no automatic changes.

## Reserved turns, approvals and events (#823)

**Not advertised or executable in B1.** One attached session and one active run; no queued turns, steering, frontend tools/skills or auth mutations.

- `turn.start`, params `{ "session_id":string, "prompt":string }`: result `{ "run_id":string, "accepted":true }` means admission **only**, not persisted user input or successful execution. UUID run IDs scope to child + session. Missing/wrong session → `session_missing`/`stale_session`; another run/cleanup → `busy`; preflight rejection emits no persisted acknowledgement. Existing complete runner performs provider/tools/Code Mode/MCP/subagents/compaction.
- `turn.cancel`, params `{ "session_id":string, "run_id":string }`: result `{ "cancellation_requested":true }`; idempotent for the active run, no guarantee tools roll back. Wrong/finished run → `stale_run`. Terminal event follows cleanup, not this acknowledgement.
- `approval.answer`, params `{ "session_id":string, "run_id":string, "approval_id":string, "allow":boolean }`: result `{ "recorded":true }` for exactly one winning reply. Wrong/expired/answered identity → `stale_approval`; never authorize again. Approval expires after 60,000 ms and defaults deny on expiry/cancel/disconnect. Global MCP startup approvals remain separate and cannot be bypassed by this operation.

Every run event `data` includes `session_id`, `run_id`:

| Event | Additional data / meaning |
| --- | --- |
| `input.persisted` | `message_id`, `durable:true`, `revision`; emitted only after required input append succeeds, before provider execution |
| `message.delta` | `message_id`, `part`, `text`; best-effort redacted append to an assistant segment |
| `message.reconcile` | `message_id`, `part`, `text`, `last_part`, `partial`; authoritative replacement chunks, part starts at 0, final part completes reconciliation, not run execution |
| `activity` | `activity_id`, `kind` (`tool`, `subagent`, `compaction`), `state` (`started`, `completed`, `failed`), `name`, `summary`; summary at most 1024 UTF-8 bytes; no raw params/results |
| `approval.requested` | `approval_id`, `summary`, `expires_in_ms`; safe summary at most 1024 bytes, run-scoped UUID |
| `diagnostic` | `code`, `summary`; redacted summary at most 1024 bytes, including persistence warnings |
| `run.finished` | `outcome` (`completed`, `cancelled`, `failed`), `persistence` (`durable`, `degraded`, `not_started`), `revision` (string or null), `error_code` (string or null); once, after worker/cleanup accounting |

Message IDs scope to child/session/run; tool-separated assistant segments may have separate IDs. No deltas after terminal. Reconciliation **replaces** accumulated deltas, never appends a cumulative snapshot. Final content can span frames; reconcile only when all parts arrive. Bound authoritative content to 8 MiB/run and 512 segments; exceeding limits fails with `content_limit`, reports partial/degraded status truthfully, never silent truncation. A terminal event must follow required reconciliation, unless transport fails. Deltas may coalesce/drop under pressure, authoritative reconciliation/terminal never silently drop. Failure/cancellation keeps redacted partial replies; persistence degradation must not claim durable history. Displayed completion may precede tools/append; it is never proof of run success/durability. Omit late auxiliary/title UI updates; retain their backend ownership until cleanup completes.

Delta parts start at 0 and increase per message, independently of reconciliation parts. Missing delta parts mark display incomplete until authoritative reconciliation arrives. Concatenate reconciliation parts in order only after receiving `last_part=true`; never present a missing chunk as a complete message. `turn.start` admission response precedes its events; `input.persisted` precedes provider activity. Assistant message IDs are run-scoped opaque IDs, input message ID identifies its persisted projection within the announced revision.

Reserved errors additionally: `busy`, `stale_session`, `stale_run`, `stale_approval`, `session_missing`, `session_busy`, `session_invalid`, `cwd_mismatch`, `history_limit`, `stale_revision`, `content_limit`, `provider_unavailable`, `profile_invalid`, `mcp_unavailable`, `execution_failed`, `persistence_failed`. Required-input append failure yields failed/not_started; later append failure yields degraded, regardless of displayed answer. Transport success proves delivery only. Clients must not auto-resubmit after uncertain admission.

## Synthetic B1 consumer trace

Client sends the initialization example above. Backend response (identifiers illustrative):

```json
{"protocol":"magi-code.local-agent","version":1,"type":"response","instance_id":"<child-uuid>","seq":1,"id":"r1","result":{"capabilities":["initialize","status","shutdown"],"limits":{"frame_bytes":65536,"json_depth":32,"id_bytes":64,"prompt_bytes":16384,"history_page_bytes":32768,"history_page_entries":100,"content_chunk_bytes":16384,"pending_responses":32,"requests_per_child":4096,"output_deadline_ms":2000},"status":{"state":"idle","readiness":"runtime_unavailable","provider":null,"model":null,"context_id":"<digest>","session_id":null,"run_id":null}}}
```

Then send `status` with fresh ID and `{}` params, followed by `shutdown` with another fresh ID and `{}` params. Requiring `turn.start` during initialization currently yields `unsupported_capability`; the frontend must show unavailable, not invent a chat path. Actual-process B1 coverage lives in `tests/local_agent_stdio.rs`; full runner, native frontend, live provider and Windows serve evidence remains outside this slice.
