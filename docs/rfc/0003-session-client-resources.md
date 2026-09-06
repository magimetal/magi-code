# RFC-0003: Session-scoped client tools and skills

Status: **Draft for maintainer approval; not implemented or advertised.** Tracks [#539](https://github.com/magimetal/magi-code/issues/539), under [#538](https://github.com/magimetal/magi-code/issues/538). Consumer delivery: [Companion #19](https://github.com/magimetal/magi-companion/issues/19).

The maintainer authorized drafting, not implementation. Merging this document alone does not authorize code or close #539. Approval must identify this document's commit and explicitly accept the decisions below. Subsequent changes to these boundaries require renewed approval.

## Approval decisions

| Gate | Proposed decision |
| --- | --- |
| Backend execution | A new bounded, declarative `json_transform_v1` interpreter executes client-supplied programs. No shell, native binaries, JavaScript, WASM, MCP launch, network or filesystem operations. |
| Authorization | Explicit connection opt-in plus the current session controller, limited to the pure interpreter. Neither socket UID nor a control grant authorizes general code execution. No runtime approval UI is introduced. |
| Source capture | Inline UTF-8 or safely opened workspace-relative regular files; capture bytes before registration. Never keep an executable path reference. |
| Retention | Memory-only registry and accepted-run content, hard aggregate limits, deletion after unregister/session expiry and final run cleanup. Durable attribution contains hashes, not resource bodies. Ordinary conversation/tool-result retention remains unchanged. |
| Negotiation | Persistent Unix v2 only, opt-in capability `client_resources_v1`; unchanged behavior when absent. Stdio v1 rejects the capability and methods. No new events or changed false activity flags. |
| Delivery | Both a real client-defined backend tool and an injected skill must pass deterministic process tests on macOS/Linux. Frontend execution is a separate, unsupported milestone. |

Review should approve or reject each row, especially whether a pure declarative executor satisfies the desired first backend execution model. It is intentionally not general-purpose host execution. If broader execution is required, this proposal must be revised before implementation, not silently expanded.

## Existing boundaries and non-goals

[RFC-0002](0002-persistent-service-protocol.md) remains the default persistent contract. The [stdio service](../features/application-service.md) is unchanged. This proposal does not rebuild session ownership, durable writer leases, operation reconciliation or Unix launch security.

Accepted turns remain backend-owned across disconnect. There is no implicit viewer, subscription, callback permission, uncertain-mutation resend, fallback restoration, global installation, settings mutation or frontend access to backend stores. Same-user transport is not a malware sandbox. Registered skill text is untrusted guidance, not permission to use other tools. Existing tools retain their own permission and containment checks.

## Negotiation and mode support

A v2 Unix client adds `client_resources_v1` to `initialize.payload.requested_capabilities`. This is a new reserved profile token, not an operation or subscription; existing operation-name requirements retain their meaning and the existing eight-item bound. A supporting server echoes selected profile tokens in a new bounded optional output member `negotiated_capabilities` and exposes the four methods below only on that connection. An old server rejects the unsupported request without admission. Absence selects the existing v2 operation set and response shapes, with the nonempty-registry turn rejection defined below. `capabilities` repeats the selected profile for the lifetime of the connection.

The selected capability adds a required `client_resources` capability object containing `profile_version:1`, `executors:["json_transform_v1"]`, `source_kinds:["inline","workspace_file"]` and all bounds below. Clients validate this object and an exact echoed selection before any mutation. Unknown executor/source semantics or insufficient bounds make the connection incompatible. A connection cannot renegotiate. Reconnect requires new negotiation and a new claim.

No new event names are added. Full advertised-event preflight remains mandatory, including unknown-event rejection. Requested operations do not subscribe the client to anything. Existing unsupported activity flags remain false; do not reuse a generic client-tool flag to imply frontend callbacks. Only profile-selected responses/snapshots carry the new required manifest. Connections without the profile receive existing response shapes, even when claiming a session whose resources were registered earlier.

Stdio v1 does not accept the capability. Registration/list/unregister/clear methods are unknown there; no fallback to skill injection. Persistent connections without selection likewise reject these methods as unsupported before reading sources or changing state.

## Resource identity and wire operations

Reuse RFC-0002 envelopes, ID bounds, strict request decoding, operation reservations, errors and outcome reconciliation. Every resource method requires a session and its current control token, including list. This is an explicit profile-specific exception to RFC-0002's rule that reads have null control. `list` has null operation ID; mutations require an operation ID. Authorization precedes resource lookup so foreign controllers cannot probe content or IDs.

| Method | Request payload | Success payload |
| --- | --- | --- |
| `session.resources.register` | `{"resource":Resource,"expected_revision":null}` for create, or the current revision ID for replacement | `{"entry":Descriptor}` |
| `session.resources.list` | `{}` | `{"entries":[Descriptor]}` sorted by kind/name; no bodies or source paths |
| `session.resources.unregister` | `{"resource_id":ID,"expected_revision":ID}` | `{"resource_id":ID,"removed_revision":ID}` |
| `session.resources.clear` | `{"expected_registry_revision":ID}` | `{"registry_revision":ID,"removed_count":N}` |

List/register/unregister responses also contain `registry_revision`. Allocate a fresh unpredictable registry revision on session-registry creation and each successful change. IDs follow RFC-0002's opaque 1–128-byte rule. Resource IDs are server-assigned and stable through replacement; revision IDs are fresh and immutable. A replacement identifies the existing entry by kind/name plus `expected_revision`; it cannot rename it. Removal followed by recreation gets a new resource ID. Stale expected revisions fail with `conflict`; there is no implicit overwrite or restore. Empty clear succeeds without changing the revision. Operation lookup, not blind resend, settles uncertain mutations. Existing bounded operation-outcome retention applies; expired evidence is unknown, not proof of failure.

Profile error mapping: malformed schemas/content/unsafe sources use `invalid_payload`; exhausted bounds use `limit_exceeded`; authority failures retain existing grant errors. Add profile-local `conflict` for stale revisions or name collisions and `resource_not_found` for missing IDs only after controller validation. Extend existing `unsupported_capability` to the nonempty-registry turn rejection for unselected v2 connections; clients must treat it as a definitive rejected admission, not retry with stripped resources. Document this additional rejection condition in the shipped v2 contract before enabling the profile.

`Resource` is exactly one of:

- Tool: `{"kind":"tool","name":Name,"description":Text,"source":Source}`. Captured source is a strict JSON document with `input_schema`, `output_schema`, and `program`.
- Skill: `{"kind":"skill","name":Name,"description":Text,"source":Source}`. Captured source is plain UTF-8 instruction text, not a directory, manifest, or package. No includes, referenced assets, frontmatter execution, or installation.

`Source` is exactly `{"kind":"inline","content":Text}` or `{"kind":"workspace_file","path":RelativePath}`. Unknown members are rejected throughout.

Each descriptor contains `resource_id`, `revision_id`, `kind`, `name`, `description`, `content_sha256`, `revision_sha256`, `captured_bytes`, `registered_by:{instance_id,connection_id,operation_id,grant_generation}`, and `executor` (`json_transform_v1` for tools, null for skills). Never expose the grant token, account identity or source path. Attribution identifies a connection's action, not a verified human identity.

The content digest covers exact captured UTF-8 bytes. A separate `revision_sha256` covers a domain-separated deterministic encoding of kind, name, description, executor and those bytes, so metadata changes cannot share a revision fingerprint. Define that encoding as UTF-8 `magi-client-resource-v1` followed by each field in that order, each preceded by its unsigned 64-bit big-endian byte length; null executor is the empty string. JSON key order is not canonicalized: different source bytes intentionally have different content identities.

## Backend executor

`json_transform_v1` is new execution logic, not an alias to bash, an existing tool, or MCP. Each registration provides its own schema and expression tree. The backend validates arguments, interprets that tree, validates the output and emits the normal tool result under the registered tool name and original call ID.

The expression language has four strict tagged forms:

- `{"op":"literal","value":JSON}` returns bounded literal JSON.
- `{"op":"argument","name":Name}` returns a required top-level input property.
- `{"op":"object","fields":{Name:Expression}}` evaluates fields to an object.
- `{"op":"concat","items":[Expression]}` concatenates strings only; no coercion or template expansion.

There are no loops, recursion through references, imports, dynamic evaluation, clocks, randomness or ambient environment access. The client defines behavior through composition rather than selecting an existing named backend command. Initial schemas use a deliberately small JSON Schema subset: root `type:"object"`, `properties`, `required`, and `additionalProperties:false`; properties are `string`, `boolean`, or `integer`. String properties require `maxLength` within 1–4096; integers require `minimum`/`maximum` within the v2 safe integer range. All declared properties must be required. Arrays, nested objects, refs, defaults, formats, regexes and other keywords are rejected, not ignored. Both input and output use this subset. Compile-time validation rejects undeclared argument references; runtime validation rejects type mismatches or invalid output. JSON duplicate keys and nonfinite/out-of-range numbers are rejected before mutation.

Example captured tool source for `client_greeting`:

```json
{
  "input_schema":{"type":"object","properties":{"name":{"type":"string","maxLength":80}},"required":["name"],"additionalProperties":false},
  "output_schema":{"type":"object","properties":{"message":{"type":"string","maxLength":100}},"required":["message"],"additionalProperties":false},
  "program":{"op":"object","fields":{"message":{"op":"concat","items":[{"op":"literal","value":"Hello, "},{"op":"argument","name":"name"}]}}}
}
```

For arguments `{"name":"Synthetic Ada"}`, the backend returns `{"message":"Hello, Synthetic Ada"}`. A companion skill can instruct the mock model to use `client_greeting` for a greeting. The process acceptance test must prove the provider actually requested this name, the interpreter ran, and the accepted revision produced the result; displaying the definition or injecting the skill is insufficient.

Execution uses existing worker/tool dispatch, bounded scheduling, cancellation, error envelopes and call/result persistence. Check cancellation before evaluation, between expression nodes and before accepting the result, respecting existing persisted-call settlement rules. Argument, evaluation, output-schema and limit failures are ordinary tool failures with the original identity, not success text or retries through another executor. Registration does not bypass permission checks on any other tool. No general async runner, subprocess or frontend callback is introduced.

Every intermediate value and concatenation is capped at 16 KiB of serialized JSON, checked before allocation growth; total evaluated-value bytes per call are capped at 256 KiB. Advertise both limits. Schema `maxLength` counts Unicode scalar values, while allocation limits count UTF-8 bytes. Deterministic node/byte budgets, not a wall-clock timeout alone, bound interpreter work.

## Validation and source capture

All counts/bytes are hard server maxima advertised by the selected profile; clients may impose smaller local limits. Bytes mean UTF-8 bytes unless stated otherwise. Wire framing and existing lower limits still apply.

| Bound | Maximum |
| --- | ---: |
| Tools / skills per session | 16 / 16 |
| Name / description | 48 / 512 bytes |
| Workspace-relative source path | 1024 bytes |
| Tool source / skill source | 32 KiB / 16 KiB |
| Active resource bytes per session | 256 KiB |
| Retained resource bytes per session, including accepted snapshots | 512 KiB |
| Retained resource bytes per daemon, including staged captures | 8 MiB |
| Resources across daemon, including pinned revisions and staged entries | 1024 |
| Captures in progress per session / daemon | 1 / 8 |
| JSON nesting / schema properties / expression nodes | 16 / 32 / 256 |
| Concatenation items / object expression fields | 32 / 32 |
| Tool argument / result JSON | 16 KiB / 16 KiB |
| Expressions evaluated per call | 256 |
| Idle unclaimed registry lifetime | 15 minutes |

Resource-byte accounting charges name, description and captured source bytes per retained revision; compiled representation is separately bounded by node/property/depth counts. Shared immutable references are charged once; metadata and compiled allocations must remain bounded by the resource count and these structural limits. Staged captures reserve worst-case bytes/count before I/O, including replacement peaks. Reject exhausted capacity with `limit_exceeded`, never evict pinned content to admit a request. Bound reads at maximum plus one byte and respect existing service request deadlines and cancellation. Oversized list/manifest responses are prevented by admission against existing frame/output limits, not truncated.

Names match `[a-z][a-z0-9_]{0,47}`. One shared namespace covers client tools and skills. Reject collisions against all built-in/MCP tool names and discovered skill names, using ASCII lowercase comparison, even if a conflicting executor is currently disabled. Do not silently prefix names or replace existing entries. Recheck against the actual tool/skill catalog at turn admission; a newly introduced collision rejects the turn before user-input persistence or execution.

Workspace-file sources must remain within the daemon's fixed canonical workspace and satisfy the existing read-tool containment and permission policy. Reject absolute paths, `.`/`..` components, symlinks in every component, directories, devices, FIFOs, sockets, invalid UTF-8, NULs and files with multiple hard links. Protected credential/state paths remain prohibited even inside the workspace. Open from a trusted workspace directory handle using no-follow, component-relative operations on macOS/Linux; a canonicalize-then-open check is insufficient. Check regular-file identity and size/mtime/ctime before and after the bounded read and reject detected changes. These checks are not a same-user malware defense or a promise of an atomic snapshot against a hostile in-place writer. The captured byte sequence itself, its hash and validation are the immutable truth. Close handles after capture and never reread paths during a turn. Never log source bodies or paths in diagnostics.

## Ownership, atomic admission and races

1. Authenticate the selected profile, instance, connection, session and current grant; reserve bounded mutation/capture capacity using existing operation handling.
2. Capture and validate outside the coordinator lock. No registry mutation has occurred. Cancellation, disconnect or expired authority discards the staged result and releases reservations.
3. Under the session coordinator, revalidate the grant, operation state, expected revision, collisions and all retained-resource budgets, then atomically publish one complete immutable revision and mutation outcome. No partial schema/skill installation.
4. Turn admission uses the same serialization boundary to validate the current catalog and pin an immutable resource manifest with the exact schema, compiled program, skill bytes and attribution. Pin before asynchronous preparation, user-input persistence or provider work. Failed admission releases every pin and reservation.
5. Registration/unregister before the admission point affects that turn; changes after it affect future turns only. Worker construction consumes only the pinned set, never the live registry. Retain it through result persistence and final cleanup, not merely until a terminal UI event.

The registry belongs to the live session identity, not its frontend connection or leased actor. Disconnect revokes control but does not remove resources or cancel accepted execution. A later controller can inspect descriptors and replace/remove entries. A connection without the selected profile may claim/replay the session, but `turn.start` rejects with existing `unsupported_capability` if the current registry is nonempty; it must reconnect with profile support before executing. Never silently execute or omit resources for an unaware client. Previously accepted turns remain unaffected. Claim is not approval for ambient execution: all registered tools remain pure transformations.

## Retention and evidence

Unregister removes future eligibility immediately. Release bodies/programs when no accepted turn or staged work references them. Control detach/disconnect starts the 15-minute idle expiry only when there is no accepted work; cleanup starts the timer if work was active. Reclaiming control resets the timer. Keep unclaimed registries in a bounded daemon-owned table independent of session actors: idle actors disappear and release writer leases immediately as RFC-0002 requires. A later claim reattaches the registry by session ID. Registries neither hold leases nor prevent normal daemon idle shutdown. V2 has no `session.close`; supported deletion paths are unregister, clear, idle expiry and daemon exit. A controlled session retains its registry within hard limits until clear or daemon exit. Daemon exit/crash loses every registry; replay never restores tools or skills automatically. No source spool files or background installation. Bound even empty table entries to 256 sessions; remove unclaimed empty entries immediately, and reconstruct an empty registry with a fresh revision when needed.

Pin accounting covers queued, running and cleaning-up work. Repeated replacements cannot grow memory beyond the retained budgets. Capacity stays unavailable until cleanup actually releases it. Deallocation is not guaranteed secure memory erasure; swap/core-dump protection is outside this contract.

For profile-selected connections, the additional `resource_manifest` member is required at these exact locations:

| Location | Value |
| --- | --- |
| Successful `turn.start` payload | Accepted manifest object. |
| Turn-start `operation.lookup` payload's nonnull `result`, state `accepted` or `terminal` | Accepted manifest object. |
| Claim `snapshot.turn`, when nonnull | Accepted manifest object as a member of `turn`. |
| Claim `snapshot.terminal`, when nonnull | Accepted manifest object as a member of `terminal`. |
| Live `turn.terminal` event payload | Accepted manifest object. |

The object is `{registry_revision,entries:[Descriptor]}`. An accepted empty set has `entries:[]`; it is not null. Null snapshot turn/terminal and null lookup results remain null, with no sibling manifest. Non-turn lookups and rejected, in-progress, expired or unknown turn lookups have no manifest. No manifest is added to other events. Unselected connections omit every added member. Evidence remains unchanged after replacement or unregister; no bodies are included. Current descriptors belong to `resources.list`, never a rewritten accepted manifest. Retained descriptor copies count toward daemon resource-byte/count budgets until their outcome/snapshot expires, even after source-body release; reserve this capacity before acceptance.

Acceptance sequence preserves RFC-0002: atomically pin the manifest and allocate the turn ID, publish the accepted operation/response, then let the existing worker perform durable writes. Persist the user input first, with the complete manifest attached as bounded local metadata in the same JSONL record, before provider work. This single-record boundary avoids a crash between separate user and attribution writes; the metadata is excluded from provider history. If this append fails after acceptance, prevent provider execution and settle the accepted turn with `persistence_failed` and `persistence:failed` through existing terminal/cleanup handling, never retrospectively reject it. Pre-acceptance validation/capacity failures remain rejected with no user write or provider work. Disconnect after acceptance does not cancel the append or run. Crash recovery uses normal session partial-record repair: a valid complete record contains both input and attribution; an incomplete record establishes neither, and no automatic re-execution is permitted. Implementation must verify that metadata survives replay/repair without entering provider payloads.

Terminal/tool evidence links the original call ID, registered name and revision ID. Reconnect uses existing claim/snapshot and operation lookup, never re-execution. Durable replay can expose the bounded manifest as optional metadata, not source material or execution permission. Live outcome retention remains RFC-0002's existing bounded contract, not indefinite activity replay.

Manifest metadata follows normal session retention/deletion, with no extra archive. Tool results and model text remain normal durable conversation data and may contain values derived from sources. Resource deletion therefore does not promise erasure of conversation outputs, provider-held prompt content, or user-created copies. Skills necessarily reach the provider; client tool schemas and descriptions do too. Programs and source paths do not, unless explicitly represented by their normal tool result. Registration responses and documentation must make these disclosure limits clear; resources must contain no credentials.

## Implementation plan after explicit approval

1. Implement strict profile negotiation and bounded DTOs, leaving the existing v1/v2 default behavior unchanged. Add independent consumer preflight fixtures before exposing the capability.
2. Add the pure interpreter, schema validation and safe capture using existing containment/cancellation helpers. Exercise it without a provider.
3. Add a session-owned bounded registry and atomic coordinator transitions, operation outcomes and pinned accepted manifests. Workers, not UI state, own execution resources.
4. Integrate registered tools into existing call dispatch and captured skills into ordered, unique, bounded instruction assembly. Preserve original tool names/call IDs and durable call-before-result ordering.
5. Add manifest persistence/replay handling, cleanup and disconnect/reconnect coverage. Publish feature docs, measured process evidence and updated repository guides only when behavior exists.

Likely integration areas are `src/service/` (protocol/coordinator/runtime), `src/tools/` (dispatch/executor), `src/skills/` and `src/instructions/` (captured guidance), and `src/sessions/` (local attribution). Exact modules follow repository evidence during implementation; do not expose runtime internals as a new public API solely for tests.

## Required tests and delivery record

All fixtures use temporary workspaces/state roots, injected mock providers, labeled synthetic data, and harmless transforms. No real credentials, user stores, live providers or real user-file mutations. Signing and live checks require separate authorization.

| Layer | Required behavior |
| --- | --- |
| Unit | Schema subset/duplicate-key rejection, expression semantics, type/result errors, cancellation, exact digest encoding, all count/byte limits and replacement peaks. |
| Capture | Reject escape/symlink/hard-link/special-file/oversize/invalid-text sources; deterministic filesystem-change hooks prove no mutable path is used after capture. |
| Protocol | Two sessions and controllers; foreign/stale grants cannot read or mutate; unknown fields/profile/methods rejected; create/replace/remove/clear compare-and-set and uncertain outcome lookup. |
| Admission | Barriers race capture/admission/unregister/disconnect; each accepted manifest is wholly old or new; failed admission has no provider work; pinned resources survive unregister through cleanup. |
| Retention | Fake clock tests idle expiry, reconnect, active cleanup, daemon/session budgets, no source restoration after restart, no bodies in manifest/logging. |
| Consumer conformance | Independently authored fixtures/decoder, full-event preflight and zero mutations on mismatch; v1/default-v2 unsupported paths; no deriving expected output from backend DTO serialization. |
| Real process | Actual isolated backend binary on macOS and Linux executes `client_greeting` alongside captured skill with a deterministic mock provider; disconnect behind an execution barrier, unregister after reclaim, release backend work and verify original revision/result after reconnect with exactly one execution. A later turn uses the changed registry. |

The process harness must launch the real service entrypoint from an isolated build with test-only dependency injection, not an in-process coordinator substitute or a second production binary. Any fixture-only injection is excluded from the shipped binary and cannot be enabled by normal clients. Exercise negotiated wire requests over a private temporary Unix socket and retain bounded synthetic transcripts. A backend barrier after admission but before evaluation makes disconnect/unregister deterministic rather than relying on sleeps.

Proposed reproducible implementation command (target does not exist yet; not evidence):

```sh
cargo test --locked --test client_resources_process -- --nocapture
```

The final implementation must publish the exact working command and build/injection configuration, fixture schema `client-resources-conformance/1`, fixture and executable SHA-256 hashes, immutable source commit, OS/architecture, selected wire/profile versions, expected transcript assertions, actual exit status, and redacted synthetic artifacts. Record macOS and Linux independently; source fixtures alone never prove executable compatibility. Skill-only success is explicitly incomplete and cannot satisfy or close #539.

Required final checks: `cargo fmt --check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, and `git diff --check`, plus focused synthetic, consumer and process commands. Record failures and unavailable platform checks separately. This design-only PR makes no claim that any of those implementation tests exist or pass.
