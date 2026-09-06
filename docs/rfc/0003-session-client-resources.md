# RFC-0003: Session-scoped application tools and skills

Status: **Unapproved draft in PR #554; not implemented or advertised.** Tracks [#539](https://github.com/magimetal/magi-code/issues/539), under [#538](https://github.com/magimetal/magi-code/issues/538). Consumer delivery: [Companion #19](https://github.com/magimetal/magi-companion/issues/19).

The user explicitly changed the intended design: applications supply tool contracts and execute calls themselves. This draft replaces the previous backend-interpreter proposal. **#539's backend-execution requirement needs explicit scope replacement; this document does not fulfill that acceptance criterion.** Approval must identify the document commit and accept the decisions below before implementation. Merging this draft alone does not authorize code or close #539.

## Decisions requiring approval

| Boundary | Proposed decision |
| --- | --- |
| Execution | The consuming application executes tools. The backend validates contracts, dispatches calls, validates returned results, and owns turn persistence. No backend interpreter, supplied program, subprocess, or executor fallback. |
| Authorization | Negotiation and session control are necessary but insufficient. Each accepted turn explicitly authorizes exact tool revisions on its initiating executor connection. |
| Disconnect | Fail pending application calls and the affected turn; report possible external effects. Never transfer or automatically redispatch calls on reconnect. No exactly-once promise for external actions. |
| Resources | Immutable captured contracts and skill instructions; memory-only bodies, bounded accepted snapshots, durable hash attribution. Unregister affects future turns only. |
| Protocol | Persistent Unix v2 only, with a separately negotiated profile for new methods, events, activity support, and output members. |
| Delivery | Independent consumer fixtures and real-service process tests must prove application execution and captured skill use on macOS/Linux. |

V1 removal is tracked separately in [#556](https://github.com/magimetal/magi-code/issues/556). The maintainer confirms there are no v1 consumers. This draft designs only v2; it neither implements v1 removal nor adds v1 support for application tools. All additions below are proposed, not statements of current service behavior.

## Relationship to RFC-0002

[RFC-0002](0002-persistent-service-protocol.md) supplies envelopes, identities, operation reservations, control fencing, writer leases, persistence, bounded delivery, and reconciliation. This profile explicitly extends its no-injected-tools boundary and changes disconnect behavior only for turns dependent on a bound application executor. Other backend work retains RFC-0002's lifetime rules.

No viewer, implicit subscription, remote transport, settings mutation, installation, restored execution permission, or frontend access to backend stores is introduced. Same-user transport is not a malware sandbox. Skills and tool descriptions are untrusted provider guidance, never authority. Existing tools retain their permission and containment checks; an application must enforce its own permissions before external actions.

## Negotiation and consumer preflight

A v2 Unix connection requests reserved profile token `application_resources_v1` in `initialize.payload.requested_capabilities`, within the existing eight-item bound. It is not an operation-name requirement or subscription. A supporting server echoes the selected token in bounded optional `negotiated_capabilities`; `capabilities` repeats this immutable selection. Unsupported selection rejects initialization without admission; reconnect requires fresh negotiation.

Selected capabilities require `application_resources:{profile_version:1,execution:"application",source_kinds:["inline","workspace_file"],limits:{...}}`, advertising every bound below. The complete selected operation/event sets include the additions below. Add profile-local activity member `application_tool_calls:true`; existing unsupported activity flags stay false. Dispatch and cancellation are ordered protocol events, not droppable activity. No approval UI or generic frontend callback capability is implied.

Before any mutation, consumers independently validate identity, transport, version, exact selection, **the entire advertised event set**, all activity flags, schemas and limits, including complete encoded output capacity. Unknown events or semantic values mean incompatibility and zero mutations. Requested operations do not subscribe; claim remains the attachment boundary. No renegotiation or fallback after rejection.

Unselected v2 connections keep RFC-0002 methods, events, activity flags and output shapes; they never receive application dispatch/cancel events. They may claim/replay, but `turn.start` rejects with `unsupported_capability` while the registry is nonempty. They cannot silently omit registered resources. Selected connections receive only the profile members specified below.

## Resource identity and methods

Reuse RFC-0002 strict decoding and opaque 1–128-byte IDs. Every resource method requires the selected profile, session and current control token, including list: a deliberate exception to null-control reads. List uses null operation ID; mutations require an operation ID. Validate authority before resource lookup or source access. Resource registration is not execution authorization.

| Method | Payload → success payload |
| --- | --- |
| `session.resources.register` | `{resource,expected_revision:null\|ID}` → `{entry:Descriptor,registry_revision:ID}` |
| `session.resources.list` | `{}` → `{entries:[Descriptor],registry_revision:ID}`; sorted by kind/name, no bodies/paths |
| `session.resources.unregister` | `{resource_id:ID,expected_revision:ID}` → `{resource_id,removed_revision,registry_revision}` |
| `session.resources.clear` | `{expected_registry_revision:ID}` → `{registry_revision,removed_count}` |

The notation `null|ID` denotes alternatives, not a literal string. Create requires null expected revision; replacement identifies kind/name plus current revision and cannot rename. Server-assigned resource IDs survive replacement; fresh immutable revision IDs identify each replacement. Recreation after removal gets a new resource ID. Registry creation and each change allocate a fresh unpredictable registry revision; empty clear leaves it unchanged. No implicit overwrite or restore. Reconcile uncertain mutations by operation lookup, never blind resend; expired evidence means unknown.

`Resource` is `{kind:"tool"|"skill",name,description,source}`. `Source` is exactly `{kind:"inline",content:Text}` or `{kind:"workspace_file",path:RelativePath}`. Tool source is strict JSON containing exactly `input_schema` and `output_schema`: a contract, not implementation. Skill source is captured UTF-8 instructions, with no includes, assets, packages or executable frontmatter. Reject unknown members and duplicate JSON keys.

`Descriptor` contains `resource_id`, `revision_id`, `kind`, `name`, `description`, `content_sha256`, `revision_sha256`, `captured_bytes`, and `registered_by:{instance_id,connection_id,operation_id,grant_generation}`. Never expose tokens, account identities or source paths. Attribution identifies a connection action, not a verified human.

Content SHA-256 covers exact captured bytes. Revision SHA-256 covers UTF-8 domain `magi-application-resource-v1`, followed by kind, name, description and captured bytes in that order, each prefixed with unsigned 64-bit big-endian byte length. JSON is not canonicalized: differing bytes intentionally yield differing identity. This immutable revision binds both schemas and metadata.

Initially both schemas require root `type:"object"`, `properties`, `required`, and `additionalProperties:false`. All properties must be required and have type string, boolean, or integer. Strings require `maxLength` in 1–4096 Unicode scalar values; integers require minimum/maximum within v2's safe integer range. Reject arrays, nested objects, refs, defaults, formats, regexes and other keywords rather than ignoring them. Reject nonfinite/out-of-range numbers. This deliberately small subset bounds validation; extending it requires renewed profile review.

## Explicit per-turn execution authority

Selected `turn.start` adds required `resources:{expected_registry_revision:ID,tool_authorizations:[{resource_id,revision_id,revision_sha256}]}`. The application first inspects the current descriptors and locally maps every authorized contract to an implementation; the backend cannot verify that implementation's safety. The array must equal the registry's complete tool set without duplicates; skills are included through the expected registry revision. An empty tool set requires an empty array. Stale or incomplete selection rejects admission, never silently narrows it.

This explicit request authorizes calls only for that accepted turn, bound to its instance, session, turn, initiating connection and grant generation. Negotiation, registration, claim, skill text and model output alone never grant execution permission. Capture authority alongside the immutable manifest under the admission lock. No reusable executor token or transferable connection binding is introduced. A later controller must authorize its own future turns; it cannot adopt old calls.

## Dispatch, results and settlement

Add events `turn.application_tool_call` and `turn.application_tool_cancel` only to selected connections. They follow RFC-0002 event identities, ordering and recipient-generation rules; dispatch goes only to the still-bound initiating executor. A call payload contains `{turn_id,call_id,provider_call_id,resource_id,revision_id,revision_sha256,name,arguments,timeout_ms}`. Allocate a fresh server call ID per dispatch; preserve the original provider call ID separately without treating it as an authority token. Reject ambiguous duplicate provider call identities within their provider response before dispatch.

Validate arguments against the accepted input schema, reserve pending capacity and encoded dispatch/result/settlement space, then persist the provider tool call and bounded binding metadata **before** dispatch. Never consult a replaced live revision. Persistence failure prevents dispatch. Mark the call dispatched under the coordinator before queueing; any uncertainty after that point is conservatively possible external execution. Never emit a second dispatch for that call, even if delivery appears lost.

Add mutation `turn.application_tool_result`, requiring current control and the original bound connection. Payload is `{turn_id,call_id,resource_id,revision_id,revision_sha256,outcome}`; outcome is exactly `{status:"success",value:JSON}` or `{status:"error",code:"execution_failed"|"permission_denied",message:Text}`. Success acknowledges `{call_id,status:"accepted"}`, meaning admitted for settlement, not already durable. Standard operation lookup resolves a lost acknowledgement without replaying the action.

Before accepting a result, validate instance/connection/session/grant, exact active turn, pending call identity and immutable revision tuple, deadline/cancellation state, result bytes and accepted output schema. Validate success only against that pinned schema; never the current registry. A malformed or schema-invalid result is rejected without advancing call state and remains pending until a valid result or deadline. A valid application error becomes an ordinary tool failure. Never disguise errors as successful text. Result acceptance atomically consumes the pending slot into bounded settlement work; persist exactly one tool result before provider continuation. Persistence failure fails the turn.

Serialize result admission, Stop, deadline and executor loss. The first terminal transition wins; at exact deadline expiry wins. Same-operation duplicates use existing operation reconciliation; another operation targeting an already settled call returns profile error `call_settled` with no effect. Foreign/stale identities use existing authority errors before call lookup. Unknown calls use `unknown_call`; revision mismatch uses `conflict`. Invalid content uses `invalid_payload`, exhausted limits `limit_exceeded`, and missing resources `resource_not_found` after authority validation. Do not expose result bodies through lookup.

Stop or deadline closes pending calls; timeout fails the turn, while Stop follows normal cancelled-turn settlement. Send ordered cancellation payload `{turn_id,call_id,reason:"cancelled"|"timeout"}` if the executor is still attached. Cancellation is advisory: it cannot prove an external action stopped or rolled back. Reject all late results without altering durable history. Do not wait indefinitely for a cancellation acknowledgement.

On detach, disconnect, or dispatch-queue failure, revoke the executor binding at the same admission boundary as control. Fail pending calls with `executor_disconnected`, stop provider continuation and settle the affected turn failed after normal persistence/cleanup. Even if no call is pending, an unfinished turn with authorized tools loses that binding and fails; skill-only turns continue normally. Already accepted results remain accepted and are persisted, not overwritten. Undispatched calls have no external execution; dispatched calls without accepted results are explicitly **uncertain**. Never rebind, transfer, resume or automatically redispatch them. The application must discard old-socket callbacks and never execute a call received under a stale local connection epoch.

For deadline, Stop or executor loss, settle each unresolved persisted call with one synthetic tool failure through the existing persistence boundary before turn cleanup; record possible external effects without inventing an application response. If persistence fails, retain the normal persistence-failed terminal outcome. The backend does not continue the model after executor loss or timeout, so it cannot automatically generate a replacement call for the failed action. A new user-requested turn is a separate intent, not recovery of the old action.

## Capture, bounds and admission

All maxima are advertised and subordinate to existing lower frame/payload/snapshot limits. Bytes mean UTF-8 bytes; JSON limits apply to encoded JSON. Admission must reject combinations that cannot fit complete responses, manifests, snapshots or terminal records, including escaping; never truncate authoritative data.

| Bound | Maximum |
| --- | ---: |
| Tools / skills per session | 16 / 16 |
| Name / description / workspace-relative path | 48 / 512 / 1024 bytes |
| Tool source / skill source | 32 KiB / 16 KiB |
| Active / retained resource bytes per session | 256 KiB / 512 KiB |
| Retained resource bytes per daemon, including staged captures | 8 MiB |
| Retained resources across daemon, including pins/staging | 1024 |
| Captures in progress per session / daemon | 1 / 8 |
| JSON nesting / properties per schema | 16 / 32 |
| Argument / result JSON / application error message | 16 KiB / 16 KiB / 512 bytes |
| Pending and settling calls per turn / daemon | 8 / 64 |
| Calls per turn, including settled evidence | 128 |
| Call deadline from dispatch admission | 120 seconds, monotonic |
| Registry table entries / idle unclaimed lifetime | 256 / 15 minutes |

Charge name, description and source per retained revision; shared immutable references count once. Bound parsed schemas by depth/property counts and call storage by count/byte limits, including queued and settling values. Reserve replacement peaks and staged worst-case bytes/count before I/O. Reserve descriptor/evidence capacity through outcome expiry even after bodies are released. Never evict pinned data to admit work. Pending-capacity exhaustion fails the undispatched call with a bounded tool error, not an unbounded queue or implicit retry.

Names match `[a-z][a-z0-9_]{0,47}` in one shared resource namespace. Reject ASCII-case-insensitive collisions with built-in/MCP tools and discovered skills, including disabled entries; no silent prefixes. Recheck the actual catalog at turn admission before user persistence or provider work.

Workspace capture uses the fixed canonical workspace and existing read containment/permission policy. Reject absolute paths, dot components, symlinks in every component, multiple hard links, nonregular files, invalid UTF-8, NULs and protected credential/state paths. Open component-relative from a trusted directory handle with no-follow semantics on macOS/Linux; canonicalize-then-open is insufficient. Read at most the limit plus one byte; check regular-file identity, size/mtime/ctime before and after and reject detected changes. Capture observes exact bytes, not a promised atomic snapshot against hostile in-place writers. Close handles and never reread during execution. No source bodies or paths in diagnostics.

Reserve capacity and authenticate first; capture/validate outside the coordinator lock under existing deadlines/cancellation. Revalidate authority, expected revisions, operation state, collisions and budgets under the coordinator before atomic publication. Disconnect or cancellation before publication discards staging. Turn admission at the same boundary captures the complete manifest, contracts, skill bytes and executor authorization before asynchronous preparation. Failed admission releases all reservations. Workers consume only the pinned set; registration/removal after admission affects future turns, never accepted calls or skill instructions.

## Retention and accepted evidence

Registries belong to live session identity, not a connection or leased actor. Unregister/clear remove future eligibility immediately, but accepted revisions survive through result persistence and cleanup. Unclaimed idle registries expire after 15 minutes; active work defers that timer until cleanup. Reclaim resets it. Idle actors still release writer leases immediately; registry tables neither hold leases nor prevent normal daemon idle shutdown. Remove unclaimed empty entries immediately. Daemon exit loses bodies and authorization; replay never restores them. No source spool files, secure-erasure promise, or `session.close` addition.

For selected connections, require `resource_manifest:{registry_revision,entries:[Descriptor],executor:null|{connection_id,grant_generation}}` in successful turn-start payloads, nonnull accepted/terminal turn-start lookup results, nonnull claim `snapshot.turn` and `snapshot.terminal`, and live turn-terminal payloads. Executor is null for skill-only/empty sets. Empty accepted entries are `[]`; null enclosing values remain null. No manifest on other operations or rejected/unknown/expired outcomes. Unselected connections omit these additions. The manifest is accepted historical evidence, never rewritten by current list contents or renewed control.

Selected active/terminal snapshots and terminal lookup/event payloads also require bounded `application_tool_calls` entries `{call_id,provider_call_id,resource_id,revision_id,revision_sha256,status,external_effects}`. Status is `pending|succeeded|failed|cancelled`; external effects is `not_dispatched|reported|uncertain`. Reported means an application result was accepted, not independently verified external state. Reserve space before each dispatch under the inherited full-snapshot budget; the 128-call ceiling does not guarantee all manifests fit. Snapshots contain no arguments/results. Reconnect must display uncertain calls as possibly executed and must not offer automatic rerun; after evidence expires, unknown is still not safe-to-retry evidence.

Preserve acceptance ordering: pin/allocate turn and publish acceptance, then persist user input with the manifest as bounded local metadata in the **same JSONL record**, before provider work. Append failure after acceptance settles failed with `persistence_failed`, never retrospective rejection. Persist call-before-result and bounded call settlement attribution; metadata is excluded from provider history. Recovery preserves valid complete records and normal cancelled/failed partial assistant replay, but never resumes external actions. Persistence failure or crash may leave incomplete evidence: reconcile without asserting nonexecution.

Skills, tool names, descriptions and schemas reach the provider; tool results and model text remain normal durable conversation data. Hash metadata follows session retention. Removing resource bodies does not erase provider-held content or derived conversation values. Registration responses/documentation must explain these disclosures; resources must contain no credentials.

## Implementation and verification after approval

1. Approve scope replacement for #539, authorization, profile isolation and disconnect uncertainty. Track v1 removal separately; no implementation in this design-only change.
2. Add strict selected-profile DTOs/preflight, schema validation and safe capture; then bounded session registries, atomic snapshots and local attribution in `src/service/` and `src/sessions/`.
3. Route application tools through existing worker dispatch in `src/tools/`, without an interpreter or alternate agent runner. Integrate captured skills through `src/skills/` and `src/instructions/`. Add connection-bound result settlement and cleanup.
4. Test schema/identity rejection, source containment, count/byte/replacement peaks, controller isolation, authorization absence/mismatch, immutable schemas after replacement, admission/unregister races, pending saturation, result/deadline/Stop races, duplicates, late results and persistence failure.
5. Use independent consumer decoders to test full-event preflight and zero mutations on mismatch, default-v2 event isolation, accepted snapshot sizing, expiry/restart nonrestoration and uncertain-result reconciliation.
6. Run the real service entrypoint over a private temporary Unix socket with a deterministic mock provider and a separate application fixture. The provider requests `client_greeting`; the application returns a schema-valid greeting; a captured skill influences that request. Prove no backend implementation executes it. Barrier tests unregister after admission, disconnect after an external-action marker but before result acceptance, reconnect, and verify pinned evidence, uncertainty and **no second dispatch/action**. Separately prove accepted calls survive unregister while the executor stays connected.

Fixtures use synthetic data and temporary state/workspaces, never credentials, live providers or user-file mutations. Fixture-only injection must not be enabled in shipped binaries. Publish exact working commands, immutable source/executable/fixture hashes, selected protocol/profile, bounded transcripts, exit status and separate macOS/Linux evidence. Proposed tests are not existing or passing tests. Implementation checks include `cargo fmt --check`, `cargo test --quiet`, `cargo clippy --all-targets --all-features -- -D warnings`, `git diff --check`, and focused consumer/process commands. Update shipped feature contracts only when implemented; document unavailable checks honestly.
