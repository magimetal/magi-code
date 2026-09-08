# Session application callbacks (limited v2 profile)

The Unix daemon supports `application_callbacks_session_v1`. It adds multiple tools, named instruction text, and a memory-only session registry to the [existing callback path](application-callbacks-inline.md). It is **not** RFC-0003's `application_resources_v1`, which still rejects initialization. Ordinary v2 and `application_callbacks_inline_v1` remain available.

## Negotiate and claim

Request only `application_callbacks_session_v1` as the callback profile in `initialize.payload.requested_capabilities`. Selecting both callback profiles rejects initialization. Check the complete capability response before mutation. The selected response advertises the four registry methods below, the existing executor/result methods, and the same callback events. No activity flags change.

Both callback profiles support the same [two-phase executor rotation and lost-response recovery](application-callbacks-inline.md#rotate-without-losing-reconnect-authority), with one pending verifier per executor and a fixed 60-second expiry. Capabilities advertise `rotation:true`, `pending_rotation_timeout_ms:60000`, `executor.rotate`, and `executor.rotate_confirm` only after callback-profile negotiation.

All registry methods require the session ID and its current control token, including list. List has a null operation ID; mutations require fresh operation IDs. Executor authority alone cannot read or change a registry. Foreign controllers are rejected before registry access.

## Registry methods

| Method | Payload |
| --- | --- |
| `session.resources.list` | `{}` |
| `session.resources.register` | `{expected_registry_revision:null_or_ID,resource:Resource}` |
| `session.resources.unregister` | `{expected_registry_revision:ID,name:Text}` |
| `session.resources.clear` | `{expected_registry_revision:null_or_ID}` |

`null_or_ID` means JSON null or a string, not a literal value. Register and clear require the expected-revision member even when null. Mutations compare the entire registry revision; mismatches reject with `invalid_payload`. Register creates or replaces the named entry. Successful changes return `{registry_revision:ID}`. Clear or removing the final entry frees the registry table slot and returns `{registry_revision:null}`. The next registration must use null. Empty clear with null is harmless. Nonempty changes allocate fresh unpredictable revision IDs.

List returns `{registry_revision:null_or_ID,entries:[Descriptor]}`, sorted by name, with no bodies or paths. Source-based resources use the identity descriptors below. Legacy resources retain `name`, `kind`, `revision_sha256`, and `captured_bytes`; their hash covers normalized serialized content, not exact submitted bytes.

Resources have these shapes:

```text
{kind:"tool",contract:{name,description,input_schema,output_schema,timeout_ms?}}
{kind:"skill",name,description,content:Text}
```

Tools use the inline profile's schema and timeout rules. Skills are plain captured instruction text, not executable packages. Names share one namespace and use the inline profile's syntax and built-in/MCP/discovered-skill/disabled-tool collision checks. Registration and turn preparation check the loaded catalog. Skills are combined in name order, separated by newlines.

### Captured sources

The same negotiated session profile also accepts `{kind:"tool"|"skill",name,description,source}`. Source is strictly `{kind:"inline",content:Text}` or `{kind:"workspace_file",path:RelativePath}`. Tool content is strict JSON with `input_schema`, `output_schema`, and optional `timeout_ms`; duplicate keys, unknown fields and invalid schema/timeout values reject. Skill content is plain UTF-8 instructions. No includes or execution are supported.

Workspace files are captured once by one daemon-wide worker, after controller authorization and expected-registry/capacity checks. Paths must be workspace-relative, at most 1,024 bytes, without empty or dot components. Every opened component uses directory-relative no-follow semantics. Symlinks, multiple hard links, nonregular files, invalid UTF-8, NULs, credential-like paths and backend state are rejected. Existing checkpoint credential/session/state exclusions are reused. Reads are bounded to source limit plus one; device/inode/link count/size/mtime/ctime are compared before and after reading and against the final path. Detected changes reject; this is not an atomic-snapshot guarantee against hostile in-place writers.

One capture slot reserves 128 KiB inside the daemon's 8 MiB resource budget. Other registrations return `configuration_busy` while it is occupied; list, unregister, clear, Stop and unrelated turns remain available. Publication rechecks connection, control generation, operation state, deadline, registry revision, catalog and budgets. Disconnect, takeover or an expired request discards staging. OS filesystem waits are not forcibly interrupted; the slot remains charged until the worker returns. No source file is opened during execution.

Source registration returns `{registry_revision,entry}`. Its descriptor contains `resource_id`, `revision_id`, `kind`, `name`, `description`, `content_sha256`, `revision_sha256`, `captured_bytes`, and `registered_by:{instance_id,connection_id,operation_id,grant_generation}`. IDs are backend-issued: replacement preserves the resource ID and allocates a fresh revision ID; removal/recreation allocates a new resource ID. Attribution is immutable per revision and identifies a connection action, not a verified person. No grant token, executor proof or source path enters the descriptor.

Content SHA-256 covers exact captured bytes. Revision SHA-256 follows RFC-0003: UTF-8 domain `magi-application-resource-v1`, followed by kind, name, description and captured bytes, each prefixed by its unsigned 64-bit big-endian byte length. Metadata-only replacement changes the revision hash but not the content hash. Exact bytes remain memory-only and count toward retained snapshot storage. Source bodies must not contain credentials: instructions and contracts reach the provider, and derived conversation values may be durable.

Source-based snapshots cannot contain legacy tools without source identity. Remove those tools before adding source resources. Legacy skills can coexist with source tools. Replacing a source entry using the legacy shape rejects rather than silently dropping its identity.

Nothing is installed or restored after daemon restart. Unclaimed idle registries expire after 15 minutes. A current controller, turn preparation, or accepted work through worker cleanup prevents expiry; the idle timer starts only after these protections end. Reclaim resets the timer. At the deadline, expiry wins over a new claim. Expiry removes future eligibility without extending accepted-outcome retention. Registry tables hold no session writer lease and do not prevent daemon idle shutdown. Operation lookup follows ordinary v2 mutation reconciliation; it does not retain resource bodies.

## Accept the complete snapshot

Send `turn.start` with the ordinary prompt and control token, plus:

```json
{
  "application": {
    "expected_registry_revision": "LISTED_REVISION",
    "executor_id": "CONFIRMED_EXECUTOR",
    "executor_generation": 1
  }
}
```

For legacy-only snapshots this authorizes all tools. Any snapshot containing source resources also requires `application.tool_authorizations:[{resource_id,revision_id,revision_sha256}]`, exactly matching its complete tool set without duplicates. Missing, extra or stale entries reject. Source skill-only snapshots require `[]`. The initiating controller must hold the executor's confirmed attachment; skill-only turns require both executor members to be present and null. Omitting application resources while a nonempty registry exists rejects with `unsupported_capability`, including on ordinary v2 and inline-profile connections. An empty registry permits an ordinary turn without `application`.

The coordinator captures the complete snapshot before asynchronous settings preparation. It rechecks controller and executor authority before worker admission. Changes during preparation or execution affect later requests, never the captured turn. Failed preparation drops its snapshot. Unregister and clear cannot remove an accepted tool's schema or instructions; these remain retained through worker cleanup.

The acceptance response and durable user record contain `application_manifest:{profile,registry_revision,resources,tools}`. `resources` contains descriptors; `tools` contains callback manifests. Source tool manifests, dispatch events, result submissions and reconnect call evidence carry the exact accepted `resource_id`, `revision_id`, and source `revision_sha256`. Results must echo all three; mismatches reject without settling the call. Legacy tools retain their inline callback hash and envelope. Bodies, paths and secrets are not persisted in manifests; descriptor attribution stays local and is excluded from provider history.

Source-based accepted manifests also contain `accepted_controller:{instance_id,connection_id,operation_id,grant_generation}` and `accepted_executor:{executor_id,executor_generation}` (null for skill-only turns). Preparation does not assign these fields: the coordinator stamps them after admission authority checks, before worker dispatch. They describe the initiating turn operation, not registration or the current controller. Acceptance, durable user metadata and reconnect evidence use identical values. Resume, executor rotation and control takeover never rewrite them; grant tokens and executor secrets are excluded.

Execution uses the existing main-turn dispatcher. Tools are not inherited by subagents. Application instructions, schemas, arguments, and results reach the provider; keep credentials out of them. The inline profile's persistence-before-dispatch, no-redispatch, timeout, cancellation, disconnect, resume, generation fencing, and original-result rules remain unchanged. A registry change never transfers executor authority.

## Reconnect evidence

After negotiating this session profile and claiming control, call `turn.application_evidence` with the session ID, current control token, null operation ID, and `{turn_id:ID}`. Executor attachment or result authority alone does not authorize reads. Ordinary v2 and the inline profile cannot use this method.

The response is `{turn_id,application_manifest,calls}`. The manifest is the accepted descriptor/tool manifest, unaffected by unregister, replacement, or executor rotation. Calls contain `call_id`, `provider_call_id`, `name`, accepted `executor_id`/`executor_generation`, `revision_sha256`, `status`, and `external_effects`; source tools also contain `resource_id` and `revision_id`. Status is `pending`, `succeeded`, `failed`, or `cancelled`. Effects are `not_dispatched` before dispatch, `uncertain` after dispatch without a reported outcome (including timeout/cancellation), or `reported` after an accepted success/error result. Reported failure does not imply rollback. Reads never redispatch work or expose arguments, result bodies, schemas, instructions, source paths, or resume secrets.

This deliberately differs from RFC-0003 snapshots: evidence has its own response budget, not fields added to assistant-bearing claim/terminal envelopes. Existing assistant-text reservation remains unchanged. Evidence reserves at most 30 KiB encoded payload per turn (including worst-case status and turn identity), leaving envelope space within the 64 KiB record limit. At most 256 turns and 32 calls per turn are retained; byte limits may reject earlier. Turn capacity is checked before worker admission and call capacity before callback acceptance/dispatch. Exhausted call evidence capacity fails the tool without dispatch.

Evidence remains memory-only while its turn operation is retained: active work does not expire; settled evidence expires with the existing 600-second outcome, not the registry's 900-second idle timer. Reads do not extend retention. Unknown, expired, or foreign-session turn IDs return `unknown_turn` after controller authorization. Retained descriptors do not keep resource bodies or writer leases alive. Daemon restart loses this evidence.

## Bounds

The capability response advertises:

- 16 tools and 16 skills per session;
- 32 KiB per complete registry storage accounting, including normalized resources, exact source bytes and descriptors (so individual source maxima do not guarantee admission);
- 16 KiB combined skill text, including reserved newline separators;
- 256 retained snapshots, 1,024 retained resource entries, and 8 MiB retained bytes (normalized snapshots plus combined instruction text) across the daemon;
- 256 nonempty registry sessions;
- 900,000 ms unclaimed registry idle timeout (`registry_idle_timeout_ms`);
- source maxima of 32 KiB per tool and 16 KiB per skill, one capture per daemon, and a 1,024-byte relative source path;
- the existing inline name, description, schema, value, executor, callback-count, and timeout bounds.

Old snapshots held by preparation or active workers remain charged after replacement or clear. A replacement reserves its whole snapshot in addition to the previous one; shared snapshot references count once. Clearing frees the table slot but not pinned capacity. Snapshot copies used for validation are synchronous and bounded by the request/snapshot limits. Existing 32 KiB payload, 64 KiB record, and operation/connection limits still apply. Saturation rejects with `limit_exceeded`; it does not evict accepted resources.

Immutable contracts and combined instructions are shared across captures and callbacks, not copied per tool. Each snapshot reserves its combined instruction allocation once in addition to its normalized resource bytes. These limits are resource accounting, not a bound on total process memory.

## Not implemented

The full RFC profile remains unsupported. This profile still uses whole-registry mutation revision checks, name-based unregister, nullable empty registry revision, name-sorted lists, and existing callback error codes rather than the RFC resource-method wire contract. Legacy resource shapes intentionally remain separate from exact-source identity. Full disabled-resource catalog discovery, RFC claim/terminal manifests and call snapshots, accepted executor/control attribution fields, and full RFC/Companion consumer preflight remain incomplete. Source capture does not imply `application_resources_v1` conformance.

## Verification

```sh
cargo test --quiet --lib application_profile_tests
cargo test --quiet --lib service::application::tests
cargo test --quiet --test unix_daemon_process application_callback_
```

The independent JSON process fixture runs the shipped daemon with a local HTTP provider. It captures two tool contracts and skill instructions from workspace files, then holds the first provider response after acceptance while the files are changed, resources unregistered, and replacements registered. Both original callbacks still use and require their original revision tuples; provider continuation retains the original instructions and definitions. Later turns see replacements. Additional process tests reject symlinks, hard links, unsafe paths, oversize/invalid bytes and malformed tool JSON, and verify exact hashes, stable resource IDs, fresh revision IDs, attribution and path/body privacy. Coordinator tests deterministically discard staged capture after control loss, registry mutation or deadline expiry.

Fake-time tests check exact registry expiry, reclaim reset, old captured instructions after replacement, disconnected preparation and worker cleanup protection, writer-lease release, and independent 600-second terminal-outcome expiry.

Executed on macOS. Linux and a separate Companion application remain unverified.
