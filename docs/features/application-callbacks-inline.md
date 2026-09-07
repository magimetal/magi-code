# Inline application callbacks (limited v2 profile)

The Unix daemon implements `application_callbacks_inline_v1`. This is a **limited, separate profile**, not RFC-0003's `application_resources_v1`. The full RFC token still rejects initialization. Stdio v1 and ordinary v2 are unchanged.

This profile accepts one inline tool contract and optional captured instruction text on each turn. The application executes the tool; the daemon has no implementation or fallback. Accepted contracts cannot change during that turn. Nothing is installed or restored after restart.
For multiple tools, session registration, and skill-only turns, negotiate the separate [session callback profile](application-callbacks-session.md). Both profiles share executor rotation below.

## Negotiate before mutation

Request `application_callbacks_inline_v1` in v2 `initialize.payload.requested_capabilities`. Initialization's `payload.capabilities` and subsequent `capabilities` responses include:

- `negotiated_capabilities:["application_callbacks_inline_v1"]`;
- `application_callbacks`, containing the implemented bounds and unsupported features;
- the seven additional operations below;
- events `turn.application_tool_call` and `turn.application_tool_cancel` in addition to ordinary v2 events.

Validate the complete capability response before mutation. This profile adds no activity flags. Callback events are reliable, bounded messages outside the session-control event sequence: `operation_id`, `grant_generation`, and `live_sequence` are null. They go only to the executor connection, which need not control or claim the session. Reliable queue overflow disconnects that connection; it does not authorize redispatch.

## Establish executor authority

These methods have null `session_id` and `control`, and require fresh operation IDs:

| Method | Payload | Response payload |
| --- | --- | --- |
| `executor.create` | `{}` | `{executor_id,executor_generation:1,resume_secret}` |
| `executor.confirm` | `{executor_id,resume_secret}` | `{executor_id,executor_generation,pending_calls}` |
| `executor.resume` | `{executor_id,resume_secret}` | `{executor_id,executor_generation,pending_calls}` |
| `executor.rotate` | `{executor_id,executor_generation}` | `{executor_id,executor_generation,status:"rotation_pending",pending_timeout_ms:60000,resume_secret}` |
| `executor.rotate_confirm` | `{executor_id,executor_generation,resume_secret}` | `{executor_id,executor_generation,status:"rotation_confirmed"}` |
| `executor.release` | `{executor_id,executor_generation}` | `{status:"released"}` |

Instance identity comes from the v2 envelope. Creation is provisional for 60 seconds. Confirmation must use the issuing connection. Resume can confirm a live provisional executor, attaches the requesting connection, and increments its generation. Old connections/generations cannot submit results or release the executor. One executor may attach to each connection; there are at most 256 records. Confirmed disconnected executors expire after 15 minutes when not pinned by an active turn. Release invalidates the proof without transferring outstanding calls.

The secret is 32 random bytes encoded as base64url. The daemon stores only SHA-256 verifiers and compares proofs in constant time. Keep secrets in private application memory or an OS credential store. A secret appears only in its direct create/rotate response, never in operation lookup, provider requests, events, logs, or session records. A lost create response cannot recover the secret: let the provisional record expire. Mutation lookup retains sanitized status/identity, not proofs or result bodies. Duplicate operations never execute again.

### Rotate without losing reconnect authority

Both callback profiles advertise `rotation:true` and `pending_rotation_timeout_ms:60000`; ordinary v2 and stdio do not advertise these methods. Payloads reject missing, mistyped, or extra members. Rotation requires the confirmed current connection and exact executor generation, not merely a session control token or knowledge of an executor ID.

Rotation keeps the current proof valid and stores at most one candidate verifier per executor. A fresh rotate operation replaces any pending candidate. The candidate expires after exactly 60 monotonic seconds, even while connected or pinned by a turn; at the deadline, expiry wins. There is no timeout override. Confirmation with the candidate proof promotes it and revokes the old proof atomically, without changing the connection generation. `executor.confirm` does not confirm rotation.

- **Lost rotate reply:** never recover or replay its secret. Lookup can report the historical `rotation_pending` response (without the secret), not whether the candidate is still live. Keep the old proof; resume with it or start a fresh rotation from the current attachment.
- **Lost confirmation reply:** retain both proofs locally. Lookup on the original connection reports `rotation_confirmed` if committed. A fresh resume with the new proof either uses the confirmed proof or promotes the still-live candidate, increments the generation, and fences the old socket. If candidate expiry won, use the old proof and rotate again.
- **Old-proof resume:** increments generation and cancels any pending candidate. Superseded, expired, and cancelled candidates cannot subsequently confirm or resume. Wrong proofs and stale attachments/generations return `stale_connection`.
- **Duplicate operation:** returns `operation_already_known` for the same request identity; use `operation.lookup` for retained status. No retry re-executes rotation or returns a secret. A fresh confirmation operation after settlement returns `stale_connection`; it does not reapply confirmation. Lookup is historical operation evidence, not current executor state. It remains available after reconnect within ordinary operation retention; it grants no executor authority.

Disconnect does not extend the candidate deadline. Release or daemon restart discards both verifiers. Rotation never changes outstanding call IDs, deadlines, contracts, or session control, and emits no events.

## Start a captured turn

Use the ordinary session claim and control token. Add `application` to `turn.start.payload`:

```json
{
  "prompt": "Follow the captured greeting instructions.",
  "application": {
    "executor_id": "ISSUED_ID",
    "executor_generation": 1,
    "tool": {
      "name": "client_greeting",
      "description": "Ask the application for a greeting",
      "input_schema": {
        "type": "object",
        "properties": {"name": {"type": "string", "maxLength": 100}},
        "required": ["name"],
        "additionalProperties": false
      },
      "output_schema": {
        "type": "object",
        "properties": {"greeting": {"type": "string", "maxLength": 100}},
        "required": ["greeting"],
        "additionalProperties": false
      }
    },
    "skill": "Use client_greeting instead of inventing a greeting."
  }
}
```

The controller must also hold the confirmed executor attachment at admission. Omitting `application` runs an ordinary turn. `skill` is optional text, not a discovered skill package; it is added to the main turn's instructions. Callback tools are not inherited by subagents. Tool descriptions, schemas, instructions, arguments, and results reach the provider. Do not include credentials.

The acceptance response includes `application_manifest:{profile,executor_id,executor_generation,name,revision_sha256}`. The hash covers the normalized serialized inline turn, including the effective timeout and instruction text; it is **not** RFC-0003's resource revision hash. The same manifest is stored beside user input in one record, not in provider-visible user text. Each provider call and server call binding is persisted before dispatch. Results are persisted through the normal tool lifecycle before provider continuation.

## Execute once and return the original result

`turn.application_tool_call.payload` contains:

```text
{turn_id,call_id,provider_call_id,executor_id,executor_generation,
 revision_sha256,name,arguments,timeout_ms}
```

Map the accepted contract to a local implementation and enforce your application's permissions before acting. Retain the call ID and original result until acknowledgment/reconciliation. Never execute the action again to recover a missing response.

Submit `turn.application_tool_result` with the pinned session ID, null control, a fresh operation ID, and:

```text
{turn_id,call_id,executor_id,executor_generation,revision_sha256,
 outcome:{status:"success",value:JSON}}
```

An application failure is `{status:"error",code:"execution_failed"|"permission_denied",message:Text}`. Success returns `{call_id,status:"accepted"}`: admitted for persistence, not already durable. Invalid schemas remain pending. Foreign/stale attachments return `stale_connection`; mismatched binding/content returns `invalid_payload`; unknown, settled, cancelled, or expired calls return `unknown_turn` in this limited profile.

On reconnect, negotiate again, then resume using the current secret (or follow rotation recovery above). `pending_calls` contains call/session/turn/provider IDs, `pending` or `waiting_for_executor` status, and remaining milliseconds—never arguments. Resume does not claim the session. Use its new generation to submit the retained original result. Neither resume nor lookup redispatches an action or restores lost arguments.

## Waits and bounds

- `timeout_ms` is an integer from 1,000 through 600,000, default 120,000. Null, fractional, string, and out-of-range values reject admission.
- Execution time starts when dispatch is admitted. Disconnect/resume cannot reset it. A callback needing an absent executor waits at most 60 seconds, starting at callback need, not disconnect.
- Stop remains responsive. Timeout/availability failure fails the turn; Stop cancels it. Synthetic tool results identify `tool_timeout`, `executor_unavailable`, or `cancelled`, and `uncertain` versus `not_dispatched` effects. Terminal envelopes retain ordinary v2 error codes.
- Dispatch cancellation is advisory. `turn.application_tool_cancel` names the turn/call and reason (`cancelled` or `tool_timeout`). It does not prove rollback or stopped external execution.
- At most 32 calls, including settled evidence for active turns, are retained across the daemon. Saturation fails the undispatched call. Provider call IDs must be nonempty, at most 128 bytes, and unique within the turn.
- Names: 48 bytes, lowercase letters/digits/underscores, starting with a letter. Descriptions: 512 bytes. Instructions: 16 KiB. Argument/result JSON: 16 KiB. Application errors: 512 bytes. Existing 32 KiB payload and 64 KiB record limits also apply.
- Schemas allow at most 32 required properties (names at most 48 bytes), root object with `additionalProperties:false`, and only string (`maxLength` 1–4096 Unicode scalars), boolean, or bounded safe integer properties. Extra keywords, nested schemas, and duplicate JSON members reject.

## Not implemented here

Session registries/register/list/unregister/clear, workspace-file capture, named application skills, skill-only turns, multiple application tools per turn, full RFC attribution, and profile-specific claim/terminal call snapshots are unsupported. Claim/replay does not restore execution authority; pending-call reconciliation is through executor resume. Existing discovered-skill and disabled-tool collisions are checked, but this is not the RFC's complete disabled-resource catalog contract. Full RFC consumer preflight and Companion integration remain separate work.

## Verification

```sh
cargo test --quiet --lib service::application::tests
cargo test --quiet --lib application_profile_tests
cargo test --quiet --test unix_daemon_process application_callback_
```

The process fixtures launch the shipped daemon over a private Unix socket and use a local HTTP provider plus an independent JSON client. They check captured instructions/tool definitions reaching the provider, persistence before client-side execution, disconnect/resume, original-result continuation without another dispatch, invalid proofs/results, timeout settlement without provider continuation, and absence of secrets/source instructions from durable records. Unit tests exercise fencing, deadlines, first dispatch after availability wait, cancellation/result ordering, schema/timeout validation, release, expiry, and negotiation isolation. Executed on macOS; Linux and a separate Companion consumer are not yet verified.
