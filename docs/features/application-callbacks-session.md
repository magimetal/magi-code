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

List returns `{registry_revision:null_or_ID,entries:[Descriptor]}`, sorted by name. Each descriptor contains only `name`, `kind`, `revision_sha256`, and `captured_bytes`. Descriptions, schemas, instructions, and paths are not returned. A descriptor hash covers the normalized serialized resource, including default timeout—not exact source bytes or the RFC resource hash. Keep the submitted contracts locally.

Resources have these shapes:

```text
{kind:"tool",contract:{name,description,input_schema,output_schema,timeout_ms?}}
{kind:"skill",name,description,content:Text}
```

Tools use the inline profile's schema and timeout rules. Skills are plain captured instruction text, not executable packages. Names share one namespace and use the inline profile's syntax and built-in/MCP/discovered-skill/disabled-tool collision checks. Registration and turn preparation check the loaded catalog. Skills are combined in name order, separated by newlines.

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

This authorizes **all tools** in the specified registry snapshot. The initiating controller must also hold that executor's confirmed attachment. For skill-only turns, both executor members must be present and null. Omitting application resources while a nonempty registry exists rejects with `unsupported_capability`, including on ordinary v2 and inline-profile connections. An empty registry permits an ordinary turn without `application`.

The coordinator captures the complete snapshot before asynchronous settings preparation. It rechecks controller and executor authority before worker admission. Changes during preparation or execution affect later requests, never the captured turn. Failed preparation drops its snapshot. Unregister and clear cannot remove an accepted tool's schema or instructions; these remain retained through worker cleanup.

The acceptance response and durable user record contain `application_manifest:{profile,registry_revision,resources,tools}`. `resources` contains descriptors; `tools` contains the existing inline callback manifests for the authorized tools. Each tool manifest's hash binds its contract, executor identity/generation, and combined captured instructions. Callback events and result submissions use that tool's inline revision hash and unchanged message shape, not the registry descriptor hash. Bodies and secrets are not persisted in these manifests.

Execution uses the existing main-turn dispatcher. Tools are not inherited by subagents. Application instructions, schemas, arguments, and results reach the provider; keep credentials out of them. The inline profile's persistence-before-dispatch, no-redispatch, timeout, cancellation, disconnect, resume, generation fencing, and original-result rules remain unchanged. A registry change never transfers executor authority.

## Reconnect evidence

After negotiating this session profile and claiming control, call `turn.application_evidence` with the session ID, current control token, null operation ID, and `{turn_id:ID}`. Executor attachment or result authority alone does not authorize reads. Ordinary v2 and the inline profile cannot use this method.

The response is `{turn_id,application_manifest,calls}`. The manifest is the accepted descriptor/tool manifest, unaffected by unregister, replacement, or executor rotation. Calls contain only `call_id`, `provider_call_id`, `name`, accepted `executor_id`/`executor_generation`, `revision_sha256`, `status`, and `external_effects`. Status is `pending`, `succeeded`, `failed`, or `cancelled`. Effects are `not_dispatched` before dispatch, `uncertain` after dispatch without a reported outcome (including timeout/cancellation), or `reported` after an accepted success/error result. Reported failure does not imply rollback. Reads never redispatch work or expose arguments, result bodies, schemas, instructions, or resume secrets.

This deliberately differs from RFC-0003 snapshots: evidence has its own response budget, not fields added to assistant-bearing claim/terminal envelopes. Existing assistant-text reservation remains unchanged. Evidence reserves at most 30 KiB encoded payload per turn (including worst-case status and turn identity), leaving envelope space within the 64 KiB record limit. At most 256 turns and 32 calls per turn are retained; byte limits may reject earlier. Turn capacity is checked before worker admission and call capacity before callback acceptance/dispatch. Exhausted call evidence capacity fails the tool without dispatch.

Evidence remains memory-only while its turn operation is retained: active work does not expire; settled evidence expires with the existing 600-second outcome, not the registry's 900-second idle timer. Reads do not extend retention. Unknown, expired, or foreign-session turn IDs return `unknown_turn` after controller authorization. Retained descriptors do not keep resource bodies or writer leases alive. Daemon restart loses this evidence.

## Bounds

The capability response advertises:

- 16 tools and 16 skills per session;
- 32 KiB per normalized complete registry snapshot;
- 16 KiB combined skill text, including reserved newline separators;
- 256 retained snapshots, 1,024 retained resource entries, and 8 MiB retained bytes (normalized snapshots plus combined instruction text) across the daemon;
- 256 nonempty registry sessions;
- 900,000 ms unclaimed registry idle timeout (`registry_idle_timeout_ms`);
- the existing inline name, description, schema, value, executor, callback-count, and timeout bounds.

Old snapshots held by preparation or active workers remain charged after replacement or clear. A replacement reserves its whole snapshot in addition to the previous one; shared snapshot references count once. Clearing frees the table slot but not pinned capacity. Snapshot copies used for validation are synchronous and bounded by the request/snapshot limits. Existing 32 KiB payload, 64 KiB record, and operation/connection limits still apply. Saturation rejects with `limit_exceeded`; it does not evict accepted resources.

Immutable contracts and combined instructions are shared across captures and callbacks, not copied per tool. Each snapshot reserves its combined instruction allocation once in addition to its normalized resource bytes. These limits are resource accounting, not a bound on total process memory.

## Not implemented

Workspace-file capture, exact-source hashing, RFC resource/revision IDs and attribution, per-resource execution authorization arrays, full disabled-resource catalog discovery, profile-specific claim/terminal call snapshots, and full RFC/Companion consumer preflight remain unsupported. This profile deliberately uses whole-registry revision checks and the existing callback envelopes/error codes.

## Verification

```sh
cargo test --quiet --lib application_profile_tests
cargo test --quiet --lib service::application::tests
cargo test --quiet --test unix_daemon_process application_callback_
```

The independent JSON process fixture runs the shipped daemon with a local HTTP provider. A channel gate holds the first provider response after turn acceptance while the controller unregisters both tools and the skill, then registers replacements. Both original callbacks still execute and accept original-schema results. Provider continuation retains the original instructions and definitions; later turns see replacements; a subsequent skill-only turn has no application tools. The test also checks foreign-controller rejection, list/clear, and omission of instructions/secrets from durable records. Existing process fixtures cover timeout and reconnect without redispatch. Unit tests check snapshot retention/capacity release, collision and revision rejection, aggregate instruction limits, and profile isolation.

Fake-time tests check exact registry expiry, reclaim reset, old captured instructions after replacement, disconnected preparation and worker cleanup protection, writer-lease release, and independent 600-second terminal-outcome expiry.

Executed on macOS. Linux and a separate Companion application remain unverified.
